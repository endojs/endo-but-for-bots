#![forbid(unsafe_code)]

pub fn debit(remaining: &mut u64, charge: u64) -> bool {
    // req: BALANCE-REFUSE-1
    if charge > *remaining {
        return false;
    }

    // req: BALANCE-DEBIT-1
    *remaining -= charge;
    true
}
