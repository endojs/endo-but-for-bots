use super::decimal::{Decimal, Quantifier};
use super::escape::Escape;
use super::matcher::{Feature, Member, Mode, Options, Term};
use super::tree::{Admitted, EMPTY, Node, NodeId, normalize};
use super::{Error, Event, IdentifierContinue16, Meter, Resource, Unchecked, push};

const GROUP_LIMIT: usize = 256;

#[derive(Clone, Copy)]
enum Group {
    Root,
    Plain,
    Capture,
    Assertion,
}

#[derive(Clone, Copy)]
struct Frame {
    group: Group,
    // Each immediate list builds its own left-associated tree as items arrive.
    alternatives: Option<NodeId>,
    sequence: Option<NodeId>,
}

impl Frame {
    const fn new(group: Group) -> Self {
        Self {
            group,
            alternatives: None,
            sequence: None,
        }
    }
}

pub(super) struct Parser<'src, 'meter, 'trace> {
    pub(super) source: &'src [u32],
    pub(super) pos: usize,
    pub(super) unicode: bool,
    pub(super) ids: &'src dyn IdentifierContinue16,
    pub(super) meter: &'meter mut Meter<'trace>,
    frames: [Frame; GROUP_LIMIT + 1],
    depth: usize,
    capture_count: u32,
    nodes: Vec<Node>,
    members: Vec<Member>,
    references: Vec<Decimal>,
    deferred: Option<(usize, Feature)>,
}

// req: REFRONT-PATTERN-1, REFRONT-NORMAL-1
pub(super) fn parse(
    source: &[u32],
    flags: u8,
    options: Options,
    ids: &dyn IdentifierContinue16,
    meter: &mut Meter<'_>,
) -> Result<Admitted, Error> {
    let mut parser = Parser {
        source,
        pos: 0,
        unicode: options.mode == Mode::Unicode,
        ids,
        meter,
        frames: [Frame::new(Group::Root); GROUP_LIMIT + 1],
        depth: 0,
        capture_count: 0,
        nodes: Vec::new(),
        members: Vec::new(),
        references: Vec::new(),
        deferred: None,
    };
    let root = parser.disjunction()?;
    parser.check_references()?;
    if let Some((_, feature)) = parser.deferred {
        return Err(Error::Deferred(feature));
    }
    normalize(
        flags,
        options,
        root,
        &parser.nodes,
        &parser.members,
        parser.meter,
    )
}

impl Parser<'_, '_, '_> {
    pub(super) fn peek(&self, offset: usize) -> Option<char> {
        self.source
            .get(self.pos + offset)
            .and_then(|&cp| char::from_u32(cp))
    }

    // req: REFRONT-WORK-1
    pub(super) fn consume(&mut self) -> Result<u32, Error> {
        if self.pos == self.source.len() {
            return Err(Error::Pattern);
        }
        self.meter.pay(Event::Consume)?;
        let cp = self.source[self.pos];
        self.pos += 1;
        Ok(cp)
    }

    pub(super) fn require(&mut self, expected: char) -> Result<(), Error> {
        if self.peek(0) != Some(expected) {
            return Err(Error::Pattern);
        }
        self.consume()?;
        Ok(())
    }

    pub(super) fn optional(&mut self, expected: char) -> Result<bool, Error> {
        if self.peek(0) == Some(expected) {
            self.consume()?;
            return Ok(true);
        }
        Ok(false)
    }

    pub(super) fn defer(&mut self, offset: usize, feature: Feature) {
        if self.deferred.is_none_or(|(first, _)| offset < first) {
            self.deferred = Some((offset, feature));
        }
    }

    pub(super) fn reference(&mut self, offset: usize, decimal: Decimal) -> Result<(), Error> {
        self.defer(offset, Feature::Backreference);
        push(&mut self.references, decimal, self.source.len())
    }

    fn node(&mut self, node: Node) -> Result<NodeId, Error> {
        let index = self.nodes.len();
        // Each consumed code point accounts for at most one atom/wrapper and
        // one sequence/disjunction link. Stripped groups use no node.
        push(&mut self.nodes, node, 2 * self.source.len())?;
        Ok(index)
    }

    // req: REFRONT-NORMAL-1
    fn finish_alternative(&mut self) -> Result<NodeId, Error> {
        let frame = &mut self.frames[self.depth];
        let term = frame.sequence.take().unwrap_or(EMPTY);
        match frame.alternatives {
            Some(left) => self.node(Node::Alt(left, term)),
            None => Ok(term),
        }
    }

    fn quantifier_ahead(&self) -> bool {
        matches!(self.peek(0), Some('*' | '+' | '?' | '{'))
    }

    // req: REFRONT-PATTERN-1
    fn append_atom(&mut self, mut atom: NodeId, assertion: bool) -> Result<(), Error> {
        if self.quantifier_ahead() {
            if assertion {
                return Err(Error::Pattern);
            }
            let Quantifier { min, max, lazy } = self.quantifier()?;
            atom = self.node(Node::Repeat {
                child: atom,
                min,
                max,
                lazy,
            })?;
        }
        let seq = match self.frames[self.depth].sequence {
            Some(left) => self.node(Node::Seq(left, atom))?,
            None => atom,
        };
        self.frames[self.depth].sequence = Some(seq);
        Ok(())
    }

    // req: REFRONT-PATTERN-1, REFRONT-WORK-1
    fn disjunction(&mut self) -> Result<NodeId, Error> {
        while self.pos < self.source.len() {
            match self.peek(0) {
                Some('(') => self.open_group()?,
                Some(')') if self.depth != 0 => {
                    self.consume()?;
                    let child = self.finish_alternative()?;
                    let group = self.frames[self.depth].group;
                    self.depth -= 1;
                    let (atom, assertion) = match group {
                        Group::Root => unreachable!("only an open group can close"),
                        Group::Plain => (child, false),
                        Group::Capture => (self.node(Node::Capture(child))?, false),
                        Group::Assertion => (EMPTY, true),
                    };
                    self.append_atom(atom, assertion)?;
                }
                Some('|') => {
                    self.consume()?;
                    let left = self.finish_alternative()?;
                    self.frames[self.depth].alternatives = Some(left);
                }
                Some(')' | ']' | '}' | '*' | '+' | '?' | '{') => return Err(Error::Pattern),
                _ => {
                    let (atom, assertion) = self.atom()?;
                    self.append_atom(atom, assertion)?;
                }
            }
        }
        if self.depth != 0 {
            return Err(Error::Pattern);
        }
        self.finish_alternative()
    }

    // req: REFRONT-CONTROL-1, REFRONT-UNCHECKED-1, REFRONT-LIMIT-1
    fn open_group(&mut self) -> Result<(), Error> {
        let offset = self.pos;
        self.consume()?;
        let group = if !self.optional('?')? {
            Group::Capture
        } else {
            match self.peek(0) {
                Some(':') => {
                    self.consume()?;
                    Group::Plain
                }
                Some('=' | '!') => {
                    self.consume()?;
                    self.defer(offset, Feature::Lookaround);
                    Group::Assertion
                }
                Some('<') => {
                    self.consume()?;
                    if !matches!(self.peek(0), Some('=' | '!')) {
                        return Err(Error::Unchecked(Unchecked::NamedCapture));
                    }
                    self.consume()?;
                    self.defer(offset, Feature::Lookaround);
                    Group::Assertion
                }
                Some('i' | 'm' | 's' | '-') => {
                    self.modifiers()?;
                    self.defer(offset, Feature::Modifiers);
                    Group::Plain
                }
                _ => return Err(Error::Pattern),
            }
        };
        if self.depth == GROUP_LIMIT {
            return Err(Error::Resource(Resource::Depth));
        }
        self.depth += 1;
        self.frames[self.depth] = Frame::new(group);
        if matches!(group, Group::Capture) {
            self.capture_count += 1;
        }
        Ok(())
    }

    // req: REFRONT-CONTROL-1
    fn modifiers(&mut self) -> Result<(), Error> {
        let (enable, enable_repeated) = self.modifier_list()?;
        let minus = self.optional('-')?;
        let (disable, disable_repeated) = if minus {
            self.modifier_list()?
        } else {
            (0, false)
        };
        self.require(':')?;
        if enable_repeated
            || disable_repeated
            || enable & disable != 0
            || (minus && (enable | disable) == 0)
        {
            return Err(Error::Pattern);
        }
        Ok(())
    }

    fn modifier_list(&mut self) -> Result<(u8, bool), Error> {
        let mut seen = 0;
        let mut repeated = false;
        loop {
            let bit = match self.peek(0) {
                Some('i') => 1,
                Some('m') => 2,
                Some('s') => 4,
                _ => return Ok((seen, repeated)),
            };
            self.consume()?;
            repeated |= seen & bit != 0;
            seen |= bit;
        }
    }

    fn atom(&mut self) -> Result<(NodeId, bool), Error> {
        let offset = self.pos;
        let term = match self.consume()? {
            0x5E => Term::Begin,
            0x24 => Term::End,
            0x2E => Term::Dot,
            0x5B => return Ok((self.class()?, false)),
            0x5C => match self.escape(offset, false)? {
                Escape::Character(cp) => Term::Literal(cp),
                Escape::Member(member) => {
                    let start = self.members.len();
                    push(&mut self.members, member, self.source.len())?;
                    return Ok((
                        self.node(Node::Class {
                            negate: false,
                            members: start..start + 1,
                        })?,
                        false,
                    ));
                }
                Escape::Boundary(negate) => Term::WordBoundary { negate },
                Escape::Reference => return Ok((EMPTY, false)),
            },
            cp => Term::Literal(cp),
        };
        let assertion = matches!(term, Term::Begin | Term::End | Term::WordBoundary { .. });
        Ok((self.node(Node::Leaf(term))?, assertion))
    }

    // req: REFRONT-CLASS-1
    fn class(&mut self) -> Result<NodeId, Error> {
        let negate = self.optional('^')?;
        let start = self.members.len();
        let mut allow_dash_start = true;
        while self.peek(0) != Some(']') {
            let dash = self.peek(0) == Some('-');
            let mut member = self.class_atom()?;
            if (!dash || allow_dash_start)
                && self.peek(0) == Some('-')
                && self.pos + 1 < self.source.len()
                && self.peek(1) != Some(']')
            {
                self.consume()?;
                let end = self.class_atom()?;
                member = match (member, end) {
                    (Member::Range(lo, _), Member::Range(hi, _)) if lo <= hi => {
                        Member::Range(lo, hi)
                    }
                    _ => return Err(Error::Pattern),
                };
                allow_dash_start = true;
            } else {
                allow_dash_start = false;
            }
            push(&mut self.members, member, self.source.len())?;
        }
        self.consume()?;
        self.node(Node::Class {
            negate,
            members: start..self.members.len(),
        })
    }

    fn class_atom(&mut self) -> Result<Member, Error> {
        let offset = self.pos;
        let lead = self.consume()?;
        if lead == u32::from(b'\\') {
            return match self.escape(offset, true)? {
                Escape::Character(cp) => Ok(Member::Range(cp, cp)),
                Escape::Member(member) => Ok(member),
                Escape::Boundary(_) | Escape::Reference => {
                    unreachable!("assertions and references are outside classes")
                }
            };
        }
        Ok(Member::Range(lead, lead))
    }

    fn check_references(&mut self) -> Result<(), Error> {
        super::decimal::check_references(
            &self.references,
            self.capture_count,
            self.source,
            self.meter,
        )
    }
}
