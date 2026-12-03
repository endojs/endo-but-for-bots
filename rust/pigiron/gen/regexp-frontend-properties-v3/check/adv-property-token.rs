#![forbid(unsafe_code)]

use pigiron_regexp_frontend_properties_v3::{
    Error, Event, Goal, IdentifierContinue16, Literal, Meter, Resource, Slash, Units, admit,
    scan_slash,
};
use pigiron_regexp_matcher_properties_v3::{ClassMember, Term};
use pigiron_regexp_property_data::resolve_pair;
use std::cell::Cell;

#[derive(Default)]
struct RecordingIds(Cell<usize>);

impl IdentifierContinue16 for RecordingIds {
    fn id_continue(&self, cp: u32) -> bool {
        self.0.set(self.0.get() + 1);
        matches!(cp, 0x69 | 0x75)
    }
}

fn check(condition: bool) -> Result<(), &'static str> {
    condition.then_some(()).ok_or("specgraph assertion")
}

// check: REFPROP-TOKEN-1, REFPROP-ALIAS-WORK-1, REFPROP-LIMIT-1
#[test]
fn full_source_spelling_uses_one_resolution_event() -> Result<(), &'static str> {
    let ids = RecordingIds::default();
    let source_limit = 1_048_576;
    let mut body = vec![u16::from(b'A'); source_limit];
    body[..3].copy_from_slice(&[0x5c, 0x70, 0x7b]);
    body[source_limit - 1] = 0x7d;
    let flags = [0x75];
    let before_resolve = 1 + 2 * source_limit as u64;

    let mut meter = Meter::new(before_resolve, None);
    check(admit(&body, &flags, &ids, &mut meter).err() == Some(Error::Resource(Resource::Fuel)))?;
    check(meter.spent() == before_resolve && meter.remaining() == 0)?;
    let mut meter = Meter::new(before_resolve + 1, None);
    check(admit(&body, &flags, &ids, &mut meter).err() == Some(Error::Pattern))?;
    check(meter.spent() == before_resolve + 1 && meter.remaining() == 0)?;

    body.push(0x61);
    let mut trace = [Event::Project; 1];
    let mut meter = Meter::new(before_resolve + 1, Some(&mut trace));
    check(admit(&body, &flags, &ids, &mut meter).err() == Some(Error::Resource(Resource::Source)))?;
    check(meter.spent() == 0 && meter.remaining() == before_resolve + 1)?;
    check(trace == [Event::Project] && ids.0.get() == 0)
}

// check: REFPROP-LEX-1, REFPROP-TOKEN-1, REFPROP-OPERAND-1, REFPROP-ALIAS-WORK-1
#[test]
fn slashed_source_supplies_exact_original_utf16_slices() -> Result<(), &'static str> {
    let ids = RecordingIds::default();
    let token: Vec<_> = r"/😀\p{Script=Deseret}/iu;".encode_utf16().collect();
    let mut meter = Meter::new(23, None);
    let literal = Literal {
        body: Units { start: 1, end: 21 },
        flags: Units { start: 22, end: 24 },
        end: 24,
    };
    check(scan_slash(&token, Goal::RegExp, &ids, &mut meter) == Ok(Slash::Literal(literal)))?;
    check(meter.spent() == 23 && meter.remaining() == 0)?;
    let body = &token[1..21];
    let flags = &token[22..24];
    check(body == r"😀\p{Script=Deseret}".encode_utf16().collect::<Vec<_>>())?;
    check(flags == [0x69, 0x75])?;

    let mut meter = Meter::new(45, None);
    let admitted = admit(body, flags, &ids, &mut meter).map_err(|_| "specgraph assertion")?;
    check(meter.spent() == 45 && meter.remaining() == 0)?;
    let mut meter = Meter::new(3, None);
    let terms = admitted
        .terms(&mut meter)
        .map_err(|_| "specgraph assertion")?;
    let name: Vec<_> = "sc".encode_utf16().collect();
    let value: Vec<_> = "Dsrt".encode_utf16().collect();
    let property = resolve_pair(&name, &value).ok_or("invalid check property alias")?;
    check(
        terms
            == [
                Term::Seq,
                Term::Literal(0x1f600),
                Term::Class {
                    negate: false,
                    members: &[ClassMember::Property {
                        property,
                        negate: false,
                    }],
                },
            ],
    )
}

// check: REFPROP-TOKEN-1, REFPROP-ALIAS-WORK-1
#[test]
fn lone_script_fails_after_resolution() -> Result<(), &'static str> {
    let ids = RecordingIds::default();
    let body: Vec<_> = r"\p{Dsrt}".encode_utf16().collect();
    let mut trace = [Event::Project; 18];
    let mut meter = Meter::new(18, Some(&mut trace));
    check(admit(&body, &[0x75], &ids, &mut meter).err() == Some(Error::Pattern))?;
    check(meter.spent() == 18 && meter.remaining() == 0)?;
    check(trace[17] == Event::ResolveProperty && ids.0.get() == 0)
}
