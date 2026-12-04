#![forbid(unsafe_code)]

// req: RUST-UNIT-1
// The crate attribute above forbids unsafe code; the manifest and toolchain are recorded by the target.
// req-none: RUST-UNIT-2 — the graph runner checks the recorded input digest.

const I: u8 = 1;
const M: u8 = 2;
const S: u8 = 4;
const MINUS: u32 = b'-' as u32;
const COLON: u32 = b':' as u32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScopedFlags {
    pub i: bool,
    pub m: bool,
    pub s: bool,
}

// req: REMOD-SCOPE-1
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Modifiers {
    additions: u8,
    removals: u8,
}

impl Modifiers {
    // req: REMOD-SCOPE-1, REMOD-WORK-1
    pub fn apply(self, inherited: ScopedFlags) -> ScopedFlags {
        let apply_flag =
            |bit, enabled| self.additions & bit != 0 || (enabled && self.removals & bit == 0);
        ScopedFlags {
            i: apply_flag(I, inherited.i),
            m: apply_flag(M, inherited.m),
            s: apply_flag(S, inherited.s),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prefix {
    pub body_start: usize,
    pub modifiers: Modifiers,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrefixError<E> {
    Pattern,
    Charge(E),
}

fn flag_bit(terminal: u32) -> Option<u8> {
    match terminal {
        0x69 => Some(I),
        0x6d => Some(M),
        0x73 => Some(S),
        _ => None,
    }
}

// req: REMOD-SYNTAX-1, REMOD-CHARGE-1, REMOD-WORK-1
fn consume_list<E>(
    remaining: &mut &[u32],
    repeated: &mut bool,
    charge_consume: &mut impl FnMut() -> Result<(), E>,
) -> Result<u8, PrefixError<E>> {
    let mut flags = 0;
    while let Some(bit) = remaining.first().copied().and_then(flag_bit) {
        charge_consume().map_err(PrefixError::Charge)?;
        *remaining = &remaining[1..];
        // req: REMOD-EARLY-1
        *repeated |= flags & bit != 0;
        flags |= bit;
    }
    Ok(flags)
}

pub fn parse_prefix<E>(
    after_question: &[u32],
    mut charge_consume: impl FnMut() -> Result<(), E>,
) -> Result<Option<Prefix>, PrefixError<E>> {
    // req: REMOD-DISPATCH-1
    if !after_question
        .first()
        .is_some_and(|&first| first == MINUS || flag_bit(first).is_some())
    {
        return Ok(None);
    }

    let mut remaining = after_question;
    let mut repeated = false;
    // req: REMOD-SYNTAX-1, REMOD-CHARGE-1
    let additions = consume_list(&mut remaining, &mut repeated, &mut charge_consume)?;
    let has_minus = remaining.first() == Some(&MINUS);
    let removals = if has_minus {
        charge_consume().map_err(PrefixError::Charge)?;
        remaining = &remaining[1..];
        consume_list(&mut remaining, &mut repeated, &mut charge_consume)?
    } else {
        0
    };

    // req: REMOD-SYNTAX-1, REMOD-CHARGE-1, REMOD-WORK-1
    if remaining.first() != Some(&COLON) {
        return Err(PrefixError::Pattern);
    }
    charge_consume().map_err(PrefixError::Charge)?;
    remaining = &remaining[1..];

    // req: REMOD-EARLY-1
    if repeated || additions & removals != 0 || (has_minus && additions | removals == 0) {
        return Err(PrefixError::Pattern);
    }
    Ok(Some(Prefix {
        body_start: after_question.len() - remaining.len(),
        modifiers: Modifiers {
            additions,
            removals,
        },
    }))
}
