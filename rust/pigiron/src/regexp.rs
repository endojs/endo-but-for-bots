//! Shared admission and reconstruction of an original RegExp pattern.

use pigiron_regexp_frontend as frontend;
use pigiron_regexp_matcher as matcher;

use crate::store::{problem, StoreError, StoreErrorKind};

pub(crate) const TRUSTED_EVENT_LIMIT: u64 = 16_777_216;

pub(crate) struct IdentifierContinue;

impl frontend::IdentifierContinue16 for IdentifierContinue {
    fn id_continue(&self, cp: u32) -> bool {
        // Script identifiers additionally admit '$'. Unicode 16 ID_Continue
        // itself includes '_', ZWNJ and ZWJ.
        char::from_u32(cp).is_some_and(|ch| ch != '$' && crate::syntax::identifier_part(ch))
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

impl From<frontend::Error> for CompileError {
    fn from(error: frontend::Error) -> Self {
        use frontend::{Error, Resource};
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
    source: &[u16],
    flags: &[u16],
    fuel: u64,
) -> (Result<matcher::Program, CompileError>, u64) {
    let mut parser = frontend::Meter::new(fuel, None);
    let (result, matcher_spent) = compile_pattern_metered(source, flags, &mut parser);
    (result, parser.spent() + matcher_spent)
}

/// Continue after a literal scan with its original meter. Matcher work is
/// returned separately so the caller can settle the combined prefix once.
pub(crate) fn compile_pattern_metered(
    source: &[u16],
    flags: &[u16],
    parser: &mut frontend::Meter<'_>,
) -> (Result<matcher::Program, CompileError>, u64) {
    let mut matcher_spent = 0;
    let result = (|| {
        let admitted = frontend::admit(source, flags, &IdentifierContinue, parser)?;
        let terms = admitted.terms(parser)?;
        let mut builder = matcher::Meter::new(parser.remaining(), None);
        let program = matcher::compile(&terms, admitted.options(), &mut builder);
        matcher_spent = builder.spent();
        program.map_err(CompileError::from)
    })();
    (result, matcher_spent)
}

pub(crate) fn validate_stored_pattern(source: &[u16], flags: &[u8]) -> Result<(), StoreError> {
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
    let (result, _) = compile_pattern(source, &units[..flags.len()], TRUSTED_EVENT_LIMIT);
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
            let (result, spent) = compile_pattern(&source, &flags, budget);
            assert!(matches!(result, Err(CompileError::Fuel)));
            assert_eq!(spent, budget);
        }
        let (result, spent) = compile_pattern(&source, &flags, 8);
        assert!(result.is_ok());
        assert_eq!(spent, 8);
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
                compile_pattern(&source(body), &source(flags), 100).0.err(),
                Some(expected)
            );
        }
        assert!(validate_stored_pattern(&[], b"ig").is_ok());
        assert!(validate_stored_pattern(&[0xd800], b"u").is_ok());
        for flags in [&b"gg"[..], b"v", &[0xff]] {
            assert_eq!(
                validate_stored_pattern(&[], flags).unwrap_err().kind,
                StoreErrorKind::Corrupt
            );
        }
    }
}
