#[cfg(test)]
mod allocation_probe {
    use super::*;
    use Event::*;
    use std::cell::Cell;

    // The location identifies one reserve call site. The count distinguishes
    // repeated calls at that site. Only the selected checked request changes.
    thread_local! {
        static FAILURE: Cell<(u32, usize)> = const { Cell::new((0, 0)) };
    }

    pub(super) fn additional_at(line: u32, additional: usize) -> usize {
        FAILURE.with(|failure| {
            let (selected, remaining) = failure.get();
            if line != selected || remaining == 0 {
                return additional;
            }
            failure.set((selected, remaining - 1));
            if remaining == 1 {
                usize::MAX
            } else {
                additional
            }
        })
    }

    const OPTIONS: Options = Options {
        mode: Mode::Unit,
        i: false,
        m: false,
        s: false,
    };

    struct NoCaseCalls;

    impl Canonicalize16 for NoCaseCalls {
        fn canonicalize(&self, _: Mode, _: u32) -> u32 {
            panic!("case folding is disabled")
        }

        fn variants(&self, _: Mode, _: u32, _: &mut [u32; 4]) -> usize {
            panic!("case folding is disabled")
        }
    }

    fn check_failure<T>(
        site: u32,
        nth: usize,
        expected: &[Event],
        run: impl Fn(&mut Meter<'_>) -> Result<T, Error>,
    ) {
        // A fuel failure immediately before the triggering debit must leave
        // the selected reservation unattempted.
        let mut trace = [RefPair; 64];
        let fuel = expected.len() as u64 - 1;
        FAILURE.set((site, nth));
        let mut meter = Meter::new(fuel, Some(&mut trace));
        assert_eq!(run(&mut meter).err(), Some(Error::Resource(Resource::Fuel)));
        assert_eq!(meter.spent(), fuel);
        assert_eq!(meter.remaining(), 0);
        assert_eq!(FAILURE.replace((0, 0)), (site, 1));
        assert_eq!(&trace[..fuel as usize], &expected[..fuel as usize]);
        assert!(trace[fuel as usize..].iter().all(|&event| event == RefPair));

        // With fuel left, the real Vec capacity check must return Allocation
        // and every trace position after the triggering debit stays untouched.
        trace.fill(RefPair);
        let fuel = 100;
        FAILURE.set((site, nth));
        let mut meter = Meter::new(fuel, Some(&mut trace));
        let result = run(&mut meter).err();
        let spent = meter.spent();
        let remaining = meter.remaining();
        let selector = FAILURE.replace((0, 0));
        assert_eq!(
            (result, spent),
            (
                Some(Error::Resource(Resource::Allocation)),
                expected.len() as u64
            )
        );
        assert_eq!(remaining, fuel - spent);
        assert_eq!(selector, (site, 0));
        assert_eq!(&trace[..expected.len()], expected);
        assert!(
            trace[expected.len()..]
                .iter()
                .all(|&event| event == RefPair)
        );

        let mut meter = Meter::new(fuel, None);
        assert!(run(&mut meter).is_ok());
    }

    #[test]
    fn first_nodes() {
        check_failure(NODES_LINE, 1, &[ValidateTerm, BuildTerm], |meter| {
            compile(&[Term::Empty], OPTIONS, meter)
        });
    }

    const CLASS: Term<'static> = Term::Class {
        negate: false,
        members: &[super::Member::Set(Set::Digit)],
    };

    #[test]
    fn first_members() {
        check_failure(
            MEMBERS_LINE,
            1,
            &[ValidateTerm, ValidateMember, BuildTerm, BuildMember],
            |meter| compile(&[CLASS], OPTIONS, meter),
        );
    }

    #[test]
    fn later_members() {
        check_failure(
            MEMBERS_LINE,
            2,
            &[
                ValidateTerm,
                ValidateTerm,
                ValidateMember,
                ValidateTerm,
                ValidateMember,
                BuildTerm,
                BuildTerm,
                BuildMember,
                BuildTerm,
                BuildMember,
            ],
            |meter| compile(&[Term::Seq, CLASS, CLASS], OPTIONS, meter),
        );
    }

    #[test]
    fn first_input_chars() {
        check_failure(CHARS_LINE, 1, &[Decode], |meter| {
            prepare(&[0x61], Mode::Unit, meter)
        });
    }

    #[test]
    fn first_captures() {
        let mut setup = Meter::new(100, None);
        let program = compile(&[Term::Capture, Term::Empty], OPTIONS, &mut setup).unwrap();
        let input = prepare(&[], Mode::Unit, &mut setup).unwrap();
        check_failure(
            CAPTURES_LINE,
            1,
            &[Start, Init, Visit, Visit, Save, Accept, Emit],
            |meter| attempt(&program, &input, 0, &NoCaseCalls, meter),
        );
    }

    #[test]
    fn later_scratch_growth() {
        let mut setup = Meter::new(100, None);
        let program = compile(
            &[Term::Capture, Term::Capture, Term::Empty],
            OPTIONS,
            &mut setup,
        )
        .unwrap();
        let input = prepare(&[], Mode::Unit, &mut setup).unwrap();
        check_failure(STACK_LINE, 2, &[Start, Init, Init, Visit, Visit], |meter| {
            attempt(&program, &input, 0, &NoCaseCalls, meter)
        });
    }
}
