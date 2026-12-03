use std::ops::Range;

use super::matcher::{Member, Options, Term};
use super::{Error, Event, Meter, Resource, push};

const TERM_LIMIT: usize = 1024;
const CAPTURE_LIMIT: u32 = 64;
const MEMBER_LIMIT: usize = 1024;

pub(super) type NodeId = usize;
pub(super) const EMPTY: NodeId = usize::MAX;

pub(super) enum Node {
    Leaf(Term<'static>),
    Class {
        negate: bool,
        members: Range<usize>,
    },
    Seq(NodeId, NodeId),
    Alt(NodeId, NodeId),
    Capture(NodeId),
    Repeat {
        child: NodeId,
        min: u32,
        max: Option<u32>,
        lazy: bool,
    },
}

enum Record {
    Term(Term<'static>),
    Class { negate: bool, members: Vec<Member> },
}

pub struct Admitted {
    flags: u8,
    options: Options,
    captures: u32,
    terms: Vec<Record>,
}

impl Admitted {
    pub fn flags(&self) -> u8 {
        self.flags
    }

    pub fn options(&self) -> Options {
        self.options
    }

    pub fn capture_count(&self) -> u32 {
        self.captures
    }

    // req: REFRONT-PROJECT-1
    pub fn terms<'a>(&'a self, meter: &mut Meter<'_>) -> Result<Vec<Term<'a>>, Error> {
        let mut projected = Vec::new();
        for index in 0..self.terms.len() {
            meter.pay(Event::Project)?;
            let tag = match &self.terms[index] {
                Record::Term(term) => *term,
                Record::Class { negate, members } => Term::Class {
                    negate: *negate,
                    members,
                },
            };
            push(&mut projected, tag, TERM_LIMIT)?;
        }
        Ok(projected)
    }
}

// req: REFRONT-NORMAL-1, REFRONT-LIMIT-1, REFRONT-WORK-1
pub(super) fn normalize(
    flags: u8,
    options: Options,
    root: NodeId,
    nodes: &[Node],
    members: &[Member],
    meter: &mut Meter<'_>,
) -> Result<Admitted, Error> {
    let mut terms = Vec::new();
    let mut captures = 0;
    let mut pending = [EMPTY; TERM_LIMIT + 1];
    let mut len = 1;
    pending[0] = root;
    while len != 0 {
        meter.pay(Event::Emit)?;
        if terms.len() == TERM_LIMIT {
            return Err(Error::Resource(Resource::Program));
        }

        len -= 1;
        let node = if pending[len] == EMPTY {
            None
        } else {
            Some(&nodes[pending[len]])
        };
        let term = match node {
            None => Term::Empty,
            Some(Node::Leaf(term)) => *term,
            Some(Node::Seq(left, right) | Node::Alt(left, right)) => {
                pending[len] = *right;
                pending[len + 1] = *left;
                len += 2;
                if matches!(node, Some(Node::Seq(..))) {
                    Term::Seq
                } else {
                    Term::Alt
                }
            }
            Some(Node::Capture(child)) => {
                if captures == CAPTURE_LIMIT {
                    return Err(Error::Resource(Resource::Program));
                }
                captures += 1;
                pending[len] = *child;
                len += 1;
                Term::Capture
            }
            Some(Node::Repeat {
                child,
                min,
                max,
                lazy,
            }) => {
                pending[len] = *child;
                len += 1;
                Term::Repeat {
                    min: *min,
                    max: *max,
                    lazy: *lazy,
                }
            }
            Some(Node::Class {
                negate,
                members: span,
            }) => {
                push(
                    &mut terms,
                    Record::Class {
                        negate: *negate,
                        members: Vec::new(),
                    },
                    TERM_LIMIT,
                )?;
                let Some(Record::Class { members: owned, .. }) = terms.last_mut() else {
                    unreachable!("the last record is the class just appended");
                };
                for index in span.clone() {
                    meter.pay(Event::Emit)?;
                    if owned.len() == MEMBER_LIMIT {
                        return Err(Error::Resource(Resource::Program));
                    }
                    push(owned, members[index], MEMBER_LIMIT)?;
                }
                continue;
            }
        };
        push(&mut terms, Record::Term(term), TERM_LIMIT)?;
    }

    Ok(Admitted {
        flags,
        options,
        captures,
        terms,
    })
}
