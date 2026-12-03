#![forbid(unsafe_code)]

use pigiron_regexp_matcher_properties_v3::{
    Error, Event, Member, Meter, Mode, Options, Resource, Set, Term, compile,
};

const UNIT: Options = Options {
    mode: Mode::Unit,
    i: false,
    m: false,
    s: false,
};

// check: REMPROP-PARSE-1, REMPROP-LIMIT-1, REMPROP-WORK-1
#[test]
fn rejects_trailing_class_before_checking_its_member_quota() -> Result<(), &'static str> {
    let members = [Member::Set(Set::Digit); 1025];
    let class = Term::Class {
        negate: false,
        members: &members,
    };
    for (terms, error) in [
        ([Term::Empty, class], Error::InvalidProgram),
        ([Term::Capture, class], Error::Resource(Resource::Program)),
    ] {
        for (fuel, expected_error, second_event) in [
            (1, Error::Resource(Resource::Fuel), Event::Decode),
            (2, error, Event::ValidateTerm),
            (3, error, Event::ValidateTerm),
        ] {
            let mut trace = [Event::Decode; 3];
            let mut meter = Meter::new(fuel, Some(&mut trace));
            if compile(&terms, UNIT, &mut meter).err() != Some(expected_error)
                || meter.spent() != fuel.min(2)
                || trace != [Event::ValidateTerm, second_event, Event::Decode]
            {
                return Err("specgraph assertion");
            }
        }
    }
    Ok(())
}
