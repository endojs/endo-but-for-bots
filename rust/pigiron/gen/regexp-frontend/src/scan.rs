use super::{
    Error, Event, Goal, IdentifierContinue16, Literal, Meter, Resource, SOURCE_LIMIT, Slash, Units,
    raw_code_point,
};

// req: REFRONT-LEX-1, REFRONT-LIMIT-1
fn step(pos: &mut usize, width: usize, meter: &mut Meter<'_>) -> Result<(), Error> {
    if *pos + width > SOURCE_LIMIT {
        return Err(Error::Resource(Resource::Source));
    }
    meter.pay(Event::Lex)?;
    *pos += width;
    Ok(())
}

// req: REFRONT-GOAL-1, REFRONT-LEX-1
pub fn scan_slash(
    source: &[u16],
    goal: Goal,
    ids: &dyn IdentifierContinue16,
    meter: &mut Meter<'_>,
) -> Result<Slash, Error> {
    if source.first() != Some(&(b'/' as u16)) {
        return Err(Error::Boundary);
    }
    let second = source.get(1).copied();
    if matches!(second, Some(0x2F | 0x2A)) {
        return Ok(Slash::Comment);
    }

    let mut pos = 0;
    step(&mut pos, 1, meter)?;
    if goal == Goal::Div {
        if second == Some(b'=' as u16) {
            step(&mut pos, 1, meter)?;
        }
        return Ok(Slash::Division { end: pos as u32 });
    }

    let mut class = false;
    let mut escaped = false;
    let body_end = loop {
        if pos == source.len() {
            return Err(Error::Lexical);
        }
        let (cp, width) = raw_code_point(source, pos);
        if matches!(cp, 0x0A | 0x0D | 0x2028 | 0x2029) {
            return Err(Error::Lexical);
        }
        let boundary = pos;
        step(&mut pos, width, meter)?;
        if escaped {
            escaped = false;
            continue;
        }
        match cp {
            0x2F if !class => break boundary as u32,
            0x5B => class = true,
            0x5D => class = false,
            0x5C => escaped = true,
            _ => {}
        }
    };

    let flags_start = pos as u32;
    while pos < source.len() {
        let (cp, width) = raw_code_point(source, pos);
        if cp == u32::from(b'\\') || (cp != u32::from(b'$') && !ids.id_continue(cp)) {
            break;
        }
        step(&mut pos, width, meter)?;
    }

    Ok(Slash::Literal(Literal {
        body: Units {
            start: 1,
            end: body_end,
        },
        flags: Units {
            start: flags_start,
            end: pos as u32,
        },
        end: pos as u32,
    }))
}
