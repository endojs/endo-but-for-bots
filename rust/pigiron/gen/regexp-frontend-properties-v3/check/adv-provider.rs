#![forbid(unsafe_code)]

use pigiron_regexp_frontend_properties_v3::{
    Error, Event, Goal, IdentifierContinue16, Literal, Meter, Slash, Units, admit, scan_slash,
};
use std::cell::RefCell;

#[derive(Default)]
struct RecordingIds(RefCell<Vec<u32>>);

impl IdentifierContinue16 for RecordingIds {
    fn id_continue(&self, cp: u32) -> bool {
        self.0.borrow_mut().push(cp);
        matches!(cp, 0xe9 | 0x10400)
    }
}

fn check(value: bool) -> Result<(), &'static str> {
    value.then_some(()).ok_or("specgraph assertion")
}

// check: REFPROP-LEX-1, REFPROP-ESCAPE-1, REFPROP-WORK-1
#[test]
fn provider_drives_flag_lookahead_and_unit_identity_escape() -> Result<(), &'static str> {
    let ids = RecordingIds::default();
    let source: Vec<u16> = "/a/$𐐀☃".encode_utf16().collect();
    let mut trace = [Event::Project; 6];
    {
        let mut meter = Meter::new(5, Some(&mut trace));
        check(
            scan_slash(&source, Goal::RegExp, &ids, &mut meter)
                == Ok(Slash::Literal(Literal {
                    body: Units { start: 1, end: 2 },
                    flags: Units { start: 3, end: 6 },
                    end: 6,
                })),
        )?;
        check(meter.spent() == 5 && meter.remaining() == 0)?;
    }
    check(trace[..5] == [Event::Lex; 5] && trace[5] == Event::Project)?;
    check(ids.0.borrow().as_slice() == [0x10400, 0x2603])?;

    let body: Vec<u16> = r"\é".encode_utf16().collect();
    let mut meter = Meter::new(8, None);
    check(admit(&body, &[], &ids, &mut meter).err() == Some(Error::Pattern))?;
    let body: Vec<u16> = r"\☃".encode_utf16().collect();
    let mut meter = Meter::new(8, None);
    check(admit(&body, &[], &ids, &mut meter).is_ok())?;
    let body: Vec<u16> = r"\/".encode_utf16().collect();
    let mut meter = Meter::new(8, None);
    check(admit(&body, &[0x75], &ids, &mut meter).is_ok())?;
    check(ids.0.borrow().as_slice() == [0x10400, 0x2603, 0xe9, 0x2603])
}
