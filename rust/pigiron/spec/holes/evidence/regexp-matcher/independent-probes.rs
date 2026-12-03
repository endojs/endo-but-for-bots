use pigiron_regexp_matcher::*;
use std::cell::RefCell;

fn opts(mode: Mode, i: bool) -> Options { Options { mode, i, m: false, s: false } }
struct Provider(RefCell<Vec<(bool, u32)>>);
impl Canonicalize16 for Provider {
    fn canonicalize(&self, _: Mode, ch: u32) -> u32 {
        self.0.borrow_mut().push((false, ch));
        match ch { 0x41 => 0x61, _ => ch }
    }
    fn variants(&self, _: Mode, ch: u32, out: &mut [u32; 4]) -> usize {
        self.0.borrow_mut().push((true, ch));
        if matches!(ch, 0x41 | 0x61) {
            out[..2].copy_from_slice(&[0x41, 0x61]);
            2
        } else {
            out[0] = ch;
            1
        }
    }
}

#[test]
fn compile_error_order_and_cumulative_meter() {
    use Event::*;
    let terms = [Term::Alt, Term::Deferred(Feature::Property),
        Term::Repeat { min: 65537, max: Some(65536), lazy: false }];
    let mut trace = [Emit; 7];
    let options = opts(Mode::Unit, false);
    let mut meter = Meter::new(5, Some(&mut trace));
    assert!(matches!(compile(&terms, options, &mut meter), Err(Error::InvalidProgram)));
    assert_eq!(meter.spent(), 3);
    let input = prepare(&[b'a' as u16], options.mode, &mut meter).unwrap();
    assert_eq!(input.len(), 1);
    assert!(matches!(compile(&[Term::Empty], options, &mut meter), Err(Error::Resource(Resource::Fuel))));
    assert_eq!(meter.remaining(), 0);
    assert_eq!(trace, [ValidateTerm, ValidateTerm, ValidateTerm, Decode, ValidateTerm, Emit, Emit]);
}

#[test]
fn nullable_alternative_at_largest_finite_repeat_count() {
    let provider = Provider(RefCell::default());
    let mut setup = Meter::new(16, None);
    let options = opts(Mode::Unit, false);
    let p = compile(&[Term::Repeat { min: 65534, max: Some(65535), lazy: false },
        Term::Alt, Term::Empty, Term::Literal(b'a' as u32)], options, &mut setup).unwrap();
    // Each required iteration leaves a saved alternative. This fixture necessarily
    // reaches the ordinary logical quota before it can reach the finite bound.
    let input = prepare(&[b'a' as u16], options.mode, &mut setup).unwrap();
    let mut m = Meter::new(24_581, None);
    assert!(matches!(attempt(&p, &input, 0, &provider, &mut m), Err(Error::Resource(Resource::Fuel))));
    assert_eq!(m.spent(), 24_581);
    let mut m = Meter::new(24_582, None);
    assert!(matches!(attempt(&p, &input, 0, &provider, &mut m), Err(Error::Resource(Resource::Scratch))));
    assert_eq!(m.spent(), 24_582);

    let p = compile(&[Term::Repeat { min: 65535, max: Some(65535), lazy: true },
        Term::Empty], options, &mut setup).unwrap();
    let mut m = Meter::new(262_143, None);
    assert!(matches!(attempt(&p, &input, 0, &provider, &mut m), Err(Error::Resource(Resource::Fuel))));
    let mut m = Meter::new(262_144, None);
    let matched = attempt(&p, &input, 0, &provider, &mut m).unwrap().unwrap();
    assert_eq!(matched.span(), Span { start: 0, end: 0 });
    assert_eq!(m.remaining(), 0);
    assert!(provider.0.borrow().is_empty());
}

#[test]
fn bounded_decode_and_callback_debits() {
    use Event::*;
    let provider = Provider(RefCell::default());
    let options = opts(Mode::Unicode, true);
    let mut units = vec![0xd800; 1_048_576];
    units[1_048_575] = 0xdc00;
    let mut m = Meter::new(1_048_575, None);
    let input = prepare(&units, Mode::Unicode, &mut m).unwrap();
    assert_eq!(m.remaining(), 0);
    assert_eq!(input.len(), 1_048_575);
    assert_eq!(input.unit_offset(input.len()-1), Some(1_048_574));
    assert_eq!(input.unit_offset(input.len()), Some(1_048_576));
    units.push(0);
    assert!(matches!(prepare(&units, Mode::Unicode, &mut m), Err(Error::Resource(Resource::Input))));
    let members = [pigiron_regexp_matcher::Member::Range(0x61, 0x61)];
    let subject = prepare(&[0x41], Mode::Unicode, &mut Meter::new(1, None)).unwrap();
    let p = compile(&[Term::Class { negate: false, members: &members }], options, &mut Meter::new(4, None)).unwrap();
    let mut trace = [Emit; 8];
    let mut m = Meter::new(6, Some(&mut trace));
    assert!(matches!(attempt(&p, &subject, 0, &provider, &mut m), Err(Error::Resource(Resource::Fuel))));
    assert_eq!(trace, [Start, Visit, Read, Member, Variants, Candidate, Emit, Emit]);
    assert_eq!(*provider.0.borrow(), [(true, 0x41)]);
    assert!(matches!(attempt(&p, &input, input.len()+1, &provider, &mut Meter::new(0, None)), Err(Error::Boundary)));
}
