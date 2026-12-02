#![forbid(unsafe_code)]

use pigiron_fuel_balance::debit;

// check: BALANCE-DEBIT-1
#[test]
fn debits_zero_and_word_boundary_charges() -> Result<(), &'static str> {
    let word = 1_u64 << 32;
    for (initial, charge, expected) in [(2, 0, 2), (word + 1, word, 1)] {
        let mut remaining = initial;
        if !debit(&mut remaining, charge) || remaining != expected {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}

// check: BALANCE-REFUSE-1
#[test]
fn preserves_balance_on_boundary_refusals() -> Result<(), &'static str> {
    let word = 1_u64 << 32;
    for (initial, charge) in [(0, 2), (word - 1, word), (7, 9)] {
        let mut remaining = initial;
        if debit(&mut remaining, charge) || remaining != initial {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}
