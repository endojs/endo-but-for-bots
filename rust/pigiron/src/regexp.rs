//! Shared admission and reconstruction of an original RegExp pattern.

use pigiron_regexp_frontend as frontend;
use pigiron_regexp_frontend_lookahead_v2 as lookahead_frontend;
use pigiron_regexp_frontend_modifiers_v4 as scoped_frontend;
use pigiron_regexp_frontend_properties_v3 as property_frontend;
use pigiron_regexp_matcher as matcher;
use pigiron_regexp_matcher_lookahead_v2 as lookahead_matcher;
use pigiron_regexp_matcher_modifiers_v4 as scoped_matcher;
use pigiron_regexp_matcher_properties_v3 as property_matcher;

use crate::{
    compiler::ScriptProfile,
    store::{problem, StoreError, StoreErrorKind},
};

pub(crate) const TRUSTED_EVENT_LIMIT: u64 = 16_777_216;

pub(crate) struct IdentifierContinue;

impl frontend::IdentifierContinue16 for IdentifierContinue {
    fn id_continue(&self, cp: u32) -> bool {
        // Script identifiers additionally admit '$'. Unicode 16 ID_Continue
        // itself includes '_', ZWNJ and ZWJ.
        char::from_u32(cp).is_some_and(|ch| ch != '$' && crate::syntax::identifier_part(ch))
    }
}

impl lookahead_frontend::IdentifierContinue16 for IdentifierContinue {
    fn id_continue(&self, cp: u32) -> bool {
        frontend::IdentifierContinue16::id_continue(self, cp)
    }
}

impl property_frontend::IdentifierContinue16 for IdentifierContinue {
    fn id_continue(&self, cp: u32) -> bool {
        frontend::IdentifierContinue16::id_continue(self, cp)
    }
}

impl scoped_frontend::IdentifierContinue16 for IdentifierContinue {
    fn id_continue(&self, cp: u32) -> bool {
        frontend::IdentifierContinue16::id_continue(self, cp)
    }
}

pub(crate) enum Program {
    Core(matcher::Program),
    Lookahead(lookahead_matcher::Program),
    Properties(property_matcher::Program),
    Scoped(scoped_matcher::Program),
}

pub(crate) enum FrontendMeter {
    Core(frontend::Meter<'static>),
    Lookahead(lookahead_frontend::Meter<'static>),
    Properties(property_frontend::Meter<'static>),
    Scoped(scoped_frontend::Meter<'static>),
}

impl FrontendMeter {
    pub(crate) fn new(profile: ScriptProfile, fuel: u64) -> Self {
        match profile {
            ScriptProfile::RegExp43 => Self::Core(frontend::Meter::new(fuel, None)),
            ScriptProfile::RegExpLookahead44
            | ScriptProfile::StringCodeUnits45
            | ScriptProfile::BigIntPrimitive46
            | ScriptProfile::BigIntArithmetic47
            | ScriptProfile::StringCharCodeAt48
            | ScriptProfile::ArrayCallbackMethods49
            | ScriptProfile::LargeByteViews50
            | ScriptProfile::TypedArraySet51
            | ScriptProfile::NamedAsyncFunctions52
            | ScriptProfile::ArrayReduction53 => {
                Self::Lookahead(lookahead_frontend::Meter::new(fuel, None))
            }
            ScriptProfile::RegExpProperties54
            | ScriptProfile::StringFromCodePoint55
            | ScriptProfile::ArrayPrototypeToString56
            | ScriptProfile::BigIntObjects57
            | ScriptProfile::BigIntComparisons58
            | ScriptProfile::BigIntOperators59
            | ScriptProfile::ObjectDescriptors60
            | ScriptProfile::Json61
            | ScriptProfile::Proxy62
            | ScriptProfile::ObjectEnumeration63 => {
                Self::Properties(property_frontend::Meter::new(fuel, None))
            }
            // req: REGUESTSCOPE-SELECT-1, REGUESTSCOPE-WORK-1
            ScriptProfile::RegExpModifiers64
            | ScriptProfile::ArraySearch65
            | ScriptProfile::NumericGlobals66
            | ScriptProfile::WeakCollections67
            | ScriptProfile::FinalizationRegistry68
            | ScriptProfile::FinalizationRegistry69 => {
                Self::Scoped(scoped_frontend::Meter::new(fuel, None))
            }
            _ => unreachable!("RegExp frontend requires a RegExp profile"),
        }
    }

    pub(crate) fn spent(&self) -> u64 {
        match self {
            Self::Core(meter) => meter.spent(),
            Self::Lookahead(meter) => meter.spent(),
            Self::Properties(meter) => meter.spent(),
            Self::Scoped(meter) => meter.spent(),
        }
    }

    pub(crate) fn scan_slash(
        &mut self,
        suffix: &[u16],
        goal: frontend::Goal,
    ) -> Result<frontend::Slash, CompileError> {
        macro_rules! scan {
            ($leaf:ident, $meter:expr) => {{
                use $leaf::{Goal, Slash};
                let goal = match goal {
                    frontend::Goal::Div => Goal::Div,
                    frontend::Goal::RegExp => Goal::RegExp,
                };
                Ok(
                    match $leaf::scan_slash(suffix, goal, &IdentifierContinue, $meter)? {
                        Slash::Comment => frontend::Slash::Comment,
                        Slash::Division { end } => frontend::Slash::Division { end },
                        Slash::Literal(literal) => frontend::Slash::Literal(frontend::Literal {
                            body: frontend::Units {
                                start: literal.body.start,
                                end: literal.body.end,
                            },
                            flags: frontend::Units {
                                start: literal.flags.start,
                                end: literal.flags.end,
                            },
                            end: literal.end,
                        }),
                    },
                )
            }};
        }
        match self {
            Self::Core(meter) => Ok(frontend::scan_slash(
                suffix,
                goal,
                &IdentifierContinue,
                meter,
            )?),
            Self::Lookahead(meter) => scan!(lookahead_frontend, meter),
            Self::Properties(meter) => scan!(property_frontend, meter),
            // req: REGUESTSCOPE-LITERAL-1
            Self::Scoped(meter) => scan!(scoped_frontend, meter),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum CompileError {
    Syntax,
    Unsupported,
    Fuel,
    Limit(&'static str),
    Invariant,
}

macro_rules! frontend_error {
    ($leaf:ident) => {
        impl From<$leaf::Error> for CompileError {
            fn from(error: $leaf::Error) -> Self {
                use $leaf::{Error, Resource};
                match error {
                    Error::Lexical | Error::Flags | Error::Pattern => Self::Syntax,
                    Error::Unchecked(_) | Error::Deferred(_) => Self::Unsupported,
                    Error::Resource(Resource::Fuel) => Self::Fuel,
                    Error::Resource(Resource::Source) => Self::Limit("regexp-source"),
                    Error::Resource(Resource::Depth) => Self::Limit("regexp-depth"),
                    Error::Resource(Resource::Program) => Self::Limit("regexp-program"),
                    Error::Resource(Resource::Allocation) => Self::Limit("regexp-allocation"),
                    Error::Boundary => Self::Invariant,
                }
            }
        }
    };
}

frontend_error!(frontend);
frontend_error!(lookahead_frontend);
frontend_error!(property_frontend);
frontend_error!(scoped_frontend);

impl From<matcher::Error> for CompileError {
    fn from(error: matcher::Error) -> Self {
        use matcher::{Error, Resource};
        match error {
            Error::InvalidProgram | Error::Boundary => Self::Invariant,
            Error::Deferred(_) => Self::Unsupported,
            Error::Resource(Resource::Fuel) => Self::Fuel,
            Error::Resource(Resource::Program) => Self::Limit("regexp-program"),
            Error::Resource(Resource::Input) => Self::Limit("regexp-input"),
            Error::Resource(Resource::Scratch) => Self::Limit("regexp-scratch"),
            Error::Resource(Resource::Allocation) => Self::Limit("regexp-allocation"),
        }
    }
}

/// Report the exact debited prefix on every exit. Both phases share one budget.
pub(crate) fn compile_pattern(
    profile: ScriptProfile,
    source: &[u16],
    flags: &[u16],
    fuel: u64,
) -> (Result<Program, CompileError>, u64) {
    let mut parser = FrontendMeter::new(profile, fuel);
    let (result, matcher_spent) = compile_pattern_metered(source, flags, &mut parser);
    (result, parser.spent() + matcher_spent)
}

/// Continue after a literal scan with its original meter. Matcher work is
/// returned separately so the caller can settle the combined prefix once.
pub(crate) fn compile_pattern_metered(
    source: &[u16],
    flags: &[u16],
    parser: &mut FrontendMeter,
) -> (Result<Program, CompileError>, u64) {
    // Each leaf has distinct term and meter types. The same admission phases
    // keep the original scanner balance, then give the builder its remainder.
    macro_rules! compile {
        ($parser:expr, $frontend:ident, $matcher:ident, $variant:ident) => {{
            let mut matcher_spent = 0;
            let result = (|| {
                let admitted = $frontend::admit(source, flags, &IdentifierContinue, $parser)?;
                let terms = admitted.terms($parser)?;
                let mut builder = $matcher::Meter::new($parser.remaining(), None);
                let program = $matcher::compile(&terms, admitted.options(), &mut builder);
                matcher_spent = builder.spent();
                Ok(Program::$variant(program?))
            })();
            (result, matcher_spent)
        }};
    }
    match parser {
        FrontendMeter::Core(parser) => compile!(parser, frontend, matcher, Core),
        FrontendMeter::Lookahead(parser) => {
            compile!(parser, lookahead_frontend, lookahead_matcher, Lookahead)
        }
        FrontendMeter::Properties(parser) => {
            compile!(parser, property_frontend, property_matcher, Properties)
        }
        // req: REGUESTSCOPE-SELECT-1, REGUESTSCOPE-WORK-1
        FrontendMeter::Scoped(parser) => compile!(parser, scoped_frontend, scoped_matcher, Scoped),
    }
}

pub(crate) fn validate_stored_pattern(
    profile: ScriptProfile,
    source: &[u16],
    flags: &[u8],
) -> Result<(), StoreError> {
    if source.len() > 65_536 || flags.len() > 8 {
        return Err(problem(
            StoreErrorKind::Corrupt,
            "invalid RegExp point lengths",
        ));
    }
    let mut units = [0; 8];
    for (slot, byte) in units.iter_mut().zip(flags) {
        *slot = u16::from(*byte);
    }
    let (result, _) = compile_pattern(profile, source, &units[..flags.len()], TRUSTED_EVENT_LIMIT);
    match result {
        Ok(_) => Ok(()),
        Err(CompileError::Invariant | CompileError::Limit("regexp-allocation")) => {
            Err(problem(StoreErrorKind::Storage, "RegExp validator failed"))
        }
        Err(_) => Err(problem(
            StoreErrorKind::Corrupt,
            "invalid stored RegExp pattern",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use frontend::IdentifierContinue16;

    #[test]
    fn reconstruction_shares_one_budget_through_projection_and_compile() {
        let source = [u16::from(b'a')];
        let flags = [u16::from(b'i'), u16::from(b'g')];
        // Two Flag events, then Decode, Consume, Emit, Project, ValidateTerm, BuildTerm.
        for budget in 0..8 {
            let (result, spent) = compile_pattern(ScriptProfile::RegExp43, &source, &flags, budget);
            assert!(matches!(result, Err(CompileError::Fuel)));
            assert_eq!(spent, budget);
        }
        let (result, spent) = compile_pattern(ScriptProfile::RegExp43, &source, &flags, 8);
        assert!(result.is_ok());
        assert_eq!(spent, 8);
    }

    #[test]
    fn lookahead_reconstruction_pays_the_exact_frontend_and_matcher_prefix() {
        let profile = ScriptProfile::RegExpLookahead44;
        let source = r"(?=(a))\1".encode_utf16().collect::<Vec<_>>();
        let flags = [u16::from(b'd'), u16::from(b'g'), u16::from(b'u')];
        for budget in 0..44 {
            let (result, spent) = compile_pattern(profile, &source, &flags, budget);
            assert!(matches!(result, Err(CompileError::Fuel)), "{budget}");
            assert_eq!(spent, budget);
        }
        for budget in [44, 45] {
            let (result, spent) = compile_pattern(profile, &source, &flags, budget);
            assert!(matches!(result, Ok(Program::Lookahead(_))));
            assert_eq!(spent, 44);
        }
        assert!(validate_stored_pattern(profile, &source, b"dgu").is_ok());
        assert_eq!(
            validate_stored_pattern(ScriptProfile::RegExp43, &source, b"dgu")
                .unwrap_err()
                .kind,
            StoreErrorKind::Corrupt
        );
    }

    #[test]
    fn property_admission_and_reconstruction_share_exact_fuel() {
        let profile = ScriptProfile::RegExpProperties54;
        // Flag, six Decode, six Consume, and ResolveProperty. A valid alias
        // adds two Emit, one Project, and term/member validation and build.
        for (source, exact, syntax) in [(r"\p{Ll}", 21, false), (r"\p{ll}", 14, true)] {
            let source = source.encode_utf16().collect::<Vec<_>>();
            for budget in 0..=exact + 1 {
                let (result, spent) = compile_pattern(profile, &source, &[u16::from(b'u')], budget);
                assert_eq!(spent, budget.min(exact), "{budget}");
                if budget < exact {
                    assert_eq!(result.err(), Some(CompileError::Fuel));
                } else if syntax {
                    assert_eq!(result.err(), Some(CompileError::Syntax));
                } else {
                    assert!(matches!(result, Ok(Program::Properties(_))));
                }
            }
        }
    }

    #[test]
    fn lookahead_depth_failure_charges_through_the_failing_opener() {
        let profile = ScriptProfile::RegExpLookahead44;
        let source = ("(?=".repeat(257) + &")".repeat(257))
            .encode_utf16()
            .collect::<Vec<_>>();
        let exact = 1028 + 771;
        for (budget, error) in [
            (exact - 1, CompileError::Fuel),
            (exact, CompileError::Limit("regexp-depth")),
            (exact + 1, CompileError::Limit("regexp-depth")),
        ] {
            let (result, spent) = compile_pattern(profile, &source, &[], budget);
            assert_eq!(result.err(), Some(error));
            assert_eq!(spent, budget.min(exact));
        }
    }

    #[test]
    fn unicode_property_and_guest_errors_survive_composition() {
        for scalar in [0x5f, 0x200c, 0x200d, 0x10400] {
            assert!(IdentifierContinue.id_continue(scalar));
        }
        for scalar in [0x24, 0xd800, 0x110000] {
            assert!(!IdentifierContinue.id_continue(scalar));
        }
        let source = |s: &str| s.encode_utf16().collect::<Vec<_>>();
        for (body, flags, expected) in [
            ("*", "", CompileError::Syntax),
            ("a", "ii", CompileError::Syntax),
            ("(?=a)", "", CompileError::Unsupported),
            ("a", "v", CompileError::Unsupported),
        ] {
            assert_eq!(
                compile_pattern(ScriptProfile::RegExp43, &source(body), &source(flags), 100)
                    .0
                    .err(),
                Some(expected)
            );
        }
        assert!(validate_stored_pattern(ScriptProfile::RegExp43, &[], b"ig").is_ok());
        assert!(validate_stored_pattern(ScriptProfile::RegExp43, &[0xd800], b"u").is_ok());
        for flags in [&b"gg"[..], b"v", &[0xff]] {
            assert_eq!(
                validate_stored_pattern(ScriptProfile::RegExp43, &[], flags)
                    .unwrap_err()
                    .kind,
                StoreErrorKind::Corrupt
            );
        }
    }
}
