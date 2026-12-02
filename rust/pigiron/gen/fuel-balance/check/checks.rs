#![forbid(unsafe_code)]

use pigiron_fuel_balance::debit;

// check: BALANCE-DEBIT-1
#[test]
fn deducts_exact_charges_and_accepts_zero() -> Result<(), &'static str> {
    let mut remaining = 12;
    for (charge, expected) in [(5, 7), (7, 0), (0, 0)] {
        if !debit(&mut remaining, charge) || remaining != expected {
            return Err("specgraph assertion");
        }
    }

    for (initial, charge, expected) in [
        (1, 0, 1),
        (1, 1, 0),
        (u64::MAX, 0, u64::MAX),
        (u64::MAX, 1, u64::MAX - 1),
        (u64::MAX, u64::MAX - 1, 1),
        (u64::MAX, u64::MAX, 0),
    ] {
        let mut remaining = initial;
        if !debit(&mut remaining, charge) || remaining != expected {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}

// check: BALANCE-REFUSE-1
#[test]
fn preserves_the_balance_across_refusals() -> Result<(), &'static str> {
    let mut remaining = 3;
    for charge in [4, u64::MAX] {
        if debit(&mut remaining, charge) || remaining != 3 {
            return Err("specgraph assertion");
        }
    }
    if !debit(&mut remaining, 3) || remaining != 0 {
        return Err("specgraph assertion");
    }
    if debit(&mut remaining, 1) || remaining != 0 {
        return Err("specgraph assertion");
    }

    let mut remaining = u64::MAX - 1;
    if debit(&mut remaining, u64::MAX) || remaining != u64::MAX - 1 {
        return Err("specgraph assertion");
    }
    Ok(())
}

fn next_sample(state: &mut u64) -> u64 {
    // Xorshift64 with a fixed nonzero seed.
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

// check: BALANCE-DEBIT-1, BALANCE-REFUSE-1
#[test]
fn agrees_with_wide_signed_arithmetic() -> Result<(), &'static str> {
    let mut seed = 0x2c3e_52a7_9e37_79b9;
    for _ in 0..256 {
        let initial = next_sample(&mut seed);
        let sample = next_sample(&mut seed);
        for charge in [
            sample,
            initial.saturating_sub(1),
            initial,
            initial.saturating_add(1),
        ] {
            let difference = i128::from(initial) - i128::from(charge);
            let (accepted, expected) = match u64::try_from(difference) {
                Ok(balance) => (true, balance),
                Err(_) => (false, initial),
            };
            let mut remaining = initial;
            if debit(&mut remaining, charge) != accepted || remaining != expected {
                return Err("specgraph assertion");
            }
        }
    }
    Ok(())
}
