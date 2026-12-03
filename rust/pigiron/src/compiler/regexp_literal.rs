use pigiron_regexp_frontend::{Goal, Literal, Slash};

use super::ScriptProfile;

use crate::{
    heap::MAX_STRING_UNITS,
    program_wire::WireError,
    regexp::{compile_pattern_metered, CompileError as Error, FrontendMeter},
};

/// A literal whose original spelling passed both the Script scanner and the
/// strict pattern compiler.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedRegExpLiteral {
    body: Vec<u16>,
    flags: Vec<u16>,
}

impl VerifiedRegExpLiteral {
    pub fn body(&self) -> &[u16] {
        &self.body
    }

    pub fn flags(&self) -> &[u16] {
        &self.flags
    }
}

pub(super) fn verify_division(
    profile: ScriptProfile,
    suffix: &[u16],
    width: usize,
    fuel: &mut u64,
) -> Result<(), Error> {
    let mut meter = FrontendMeter::new(profile, *fuel);
    let division = meter.scan_slash(suffix, Goal::Div);
    *fuel -= meter.spent();
    match division? {
        Slash::Division { end } if end as usize == width => Ok(()),
        _ => Err(Error::Invariant),
    }
}

pub(super) fn scan(suffix: &[u16], meter: &mut FrontendMeter) -> Result<Literal, Error> {
    match meter.scan_slash(suffix, Goal::RegExp)? {
        Slash::Literal(literal) => Ok(literal),
        _ => Err(Error::Syntax),
    }
}

pub(super) fn compile_scanned(
    body: &[u16],
    flags: &[u16],
    meter: &mut FrontendMeter,
) -> (Result<VerifiedRegExpLiteral, Error>, u64) {
    if body.len() > MAX_STRING_UNITS {
        return (Err(Error::Limit("regexp-literal-length")), 0);
    }
    let (program, spent) = compile_pattern_metered(body, flags, meter);
    let literal = program.map(|_| VerifiedRegExpLiteral {
        body: body.to_vec(),
        flags: flags.to_vec(),
    });
    (literal, spent)
}

pub(super) fn source_error(error: Error) -> super::CompileError {
    match error {
        Error::Syntax => super::CompileError::RegExpSyntax,
        Error::Unsupported => super::CompileError::RegExpUnsupported,
        Error::Invariant => super::CompileError::RegExpInvariant,
        Error::Fuel | Error::Limit(_) => super::CompileError::SourceLimit,
    }
}

impl VerifiedRegExpLiteral {
    pub(crate) fn verify(
        profile: ScriptProfile,
        body: &[u16],
        flags: &[u16],
        fuel: &mut u64,
    ) -> Result<Self, WireError> {
        let mut meter = FrontendMeter::new(profile, *fuel);
        let mut matcher_spent = 0;
        let verified = (|| {
            let mut token = Vec::with_capacity(2 + body.len() + flags.len());
            token.push(u16::from(b'/'));
            token.extend_from_slice(body);
            token.push(u16::from(b'/'));
            token.extend_from_slice(flags);
            let scanned = scan(&token, &mut meter)?;
            let body_end = 1 + body.len() as u32;
            let end = token.len() as u32;
            if scanned.body.start != 1
                || scanned.body.end != body_end
                || scanned.flags.start != body_end + 1
                || scanned.flags.end != end
                || scanned.end != end
            {
                return Err(Error::Syntax);
            }
            let (result, spent) = compile_scanned(body, flags, &mut meter);
            matcher_spent = spent;
            result
        })();
        *fuel -= meter.spent() + matcher_spent;
        verified.map_err(|error| match error {
            Error::Syntax | Error::Invariant => WireError::Format,
            Error::Unsupported => WireError::Incompatible,
            Error::Fuel | Error::Limit(_) => WireError::Bounds,
        })
    }
}
