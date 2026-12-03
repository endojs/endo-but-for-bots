
#[cfg(test)]
mod auxiliary_probe {
    use super::*;
    use std::cell::Cell;
    use std::panic::{AssertUnwindSafe, catch_unwind};

    thread_local! {
        static RESERVATION: Cell<Option<Reservation>> = const { Cell::new(None) };
        static SATURATION: Cell<Option<u32>> = const { Cell::new(None) };
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Reservation {
        Armed,
        Injected,
        Retried,
    }

    struct Ids;

    impl IdentifierContinue16 for Ids {
        fn id_continue(&self, cp: u32) -> bool {
            matches!(cp, 0x30..=0x39 | 0x41..=0x5a | 0x5f | 0x61..=0x7a)
        }
    }

    pub(super) fn reservation_size(additional: usize) -> usize {
        if RESERVATION.get() == Some(Reservation::Armed) {
            RESERVATION.set(Some(Reservation::Injected));
            usize::MAX
        } else {
            additional
        }
    }

    pub(super) fn after_push(before: usize, after: usize) {
        if RESERVATION.get() == Some(Reservation::Injected) && after > before {
            RESERVATION.set(Some(Reservation::Retried));
        }
    }

    pub(super) fn record_saturation(value: u32) {
        SATURATION.set(Some(value));
    }

    #[test]
    fn decimal_reference_saturates_at_source_limit_plus_one() -> Result<(), String> {
        let body: Vec<u16> = r"\9000000".encode_utf16().collect();
        let mut meter = Meter::new(32, None);
        let error = admit(&body, &[], &Ids, &mut meter).err();
        let value = SATURATION.take();
        if error != Some(Error::Pattern) || value != Some(1_048_577) {
            return Err(format!("admission error {error:?}, saturated value {value:?}"));
        }
        Ok(())
    }

    fn projection(fuel: u64, error: Resource, injected: Option<Reservation>) -> Result<(), String> {
        let mut admission_meter = Meter::new(16, None);
        let admitted = admit(&[0x61], &[], &Ids, &mut admission_meter)
            .map_err(|error| format!("could not admit fixture: {error:?}"))?;
        let mut trace = [Event::Lex; 2];
        let mut meter = Meter::new(fuel, Some(&mut trace));
        RESERVATION.set(Some(Reservation::Armed));
        // The infallible mutant panics on capacity overflow before calling the allocator.
        let result = catch_unwind(AssertUnwindSafe(|| admitted.terms(&mut meter)));
        let observed_injection = RESERVATION.take();
        let spent = meter.spent();
        let remaining = meter.remaining();
        let result = result
            .map_err(|_| format!("capacity overflow panicked; injection={observed_injection:?}, spent={spent}, trace={trace:?}"))?
            .err();
        let expected_injection = injected.or(Some(Reservation::Armed));
        let expected_trace = if fuel == 0 {
            [Event::Lex, Event::Lex]
        } else {
            [Event::Project, Event::Lex]
        };
        if result != Some(Error::Resource(error))
            || observed_injection != expected_injection
            || spent != fuel
            || remaining != 0
            || trace != expected_trace
        {
            return Err(format!(
                "projection error {result:?}, injection {observed_injection:?}, spent {spent}, remaining {remaining}, trace {trace:?}"
            ));
        }
        Ok(())
    }

    #[test]
    fn zero_fuel_does_not_reach_reservation() -> Result<(), String> {
        projection(0, Resource::Fuel, None)
    }

    #[test]
    fn charged_projection_reports_allocation_before_push() -> Result<(), String> {
        projection(1, Resource::Allocation, Some(Reservation::Injected))
    }

    #[test]
    fn unarmed_projection_succeeds() -> Result<(), String> {
        let mut meter = Meter::new(16, None);
        let admitted = admit(&[0x61], &[], &Ids, &mut meter)
            .map_err(|error| format!("could not admit fixture: {error:?}"))?;
        let mut meter = Meter::new(1, None);
        let terms = admitted.terms(&mut meter)
            .map_err(|error| format!("ordinary projection: {error:?}"))?;
        if terms.len() != 1 || meter.spent() != 1 || meter.remaining() != 0 {
            return Err(format!("ordinary projection returned {terms:?}"));
        }
        Ok(())
    }
}
