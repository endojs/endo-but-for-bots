#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use pigiron_finalization_eligibility_order::{Cell, Job, Order, OwnerRange, QueryError};

const HIGH: u64 = 1 << 63;
const FAILED: &str = "specgraph assertion";

macro_rules! check {
    ($condition:expr) => {
        if !$condition {
            return Err(FAILED);
        }
    };
}

macro_rules! check_eq {
    ($actual:expr, $expected:expr $(,)?) => {
        check!($actual == $expected);
    };
}

fn id(value: u64) -> NonZeroU64 {
    NonZeroU64::new(value).expect("nonzero fixture identity")
}

fn order(clearing_input: u64, ordinal: u64) -> Order {
    Order {
        clearing_input: id(clearing_input),
        ordinal: id(ordinal),
    }
}

fn cell(owner: u64, clearing_input: u64, ordinal: u64) -> Cell {
    Cell {
        owner: id(owner),
        order: order(clearing_input, ordinal),
    }
}

// Select with field comparisons independent of the library's encoded keys.
fn rank(order: Order) -> (u64, u64) {
    (order.clearing_input.get(), order.ordinal.get())
}

fn vat_index(rows: &[Cell], through: Order) -> Result<Option<Cell>, &'static str> {
    Ok(rows
        .iter()
        .copied()
        .filter(|row| rank(row.order) <= rank(through))
        .min_by_key(|row| rank(row.order)))
}

fn owner_index(rows: &[Cell], range: OwnerRange) -> Result<Option<Cell>, &'static str> {
    Ok(rows
        .iter()
        .copied()
        .filter(|row| {
            row.owner == range.owner
                && rank(row.order) <= rank(range.through)
                && range
                    .after
                    .is_none_or(|after| rank(row.order) > rank(after))
        })
        .min_by_key(|row| rank(row.order)))
}

// check: ELIGORDER-KEY-1
#[test]
fn keys_are_exact_unsigned_big_endian_tuples() -> Result<(), &'static str> {
    let expected_order = [0x80, 0, 0, 0, 0, 0, 0, 9, 0, 0, 0, 0, 0, 0, 0, 7];
    let expected_owner = [
        0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x80, 0, 0, 0, 0, 0, 0, 9, 0, 0, 0, 0, 0,
        0, 0, 7,
    ];
    let row = cell(u64::MAX, HIGH + 9, 7);
    check_eq!(row.order.encode(), expected_order);
    check_eq!(Order::decode(&expected_order), Some(row.order));
    check_eq!(row.encode_owner_key(), expected_owner);
    check_eq!(Cell::decode_owner_key(&expected_owner), Some(row));
    check_eq!(Order::end_of(id(HIGH)), order(HIGH, u64::MAX));

    for [a, b] in [
        [order(HIGH - 1, u64::MAX), order(HIGH, 1)],
        [order(HIGH, HIGH - 1), order(HIGH, HIGH)],
        [order(HIGH, u64::MAX), order(u64::MAX, 1)],
    ] {
        check!(a.encode() < b.encode());
    }
    check!(
        cell(HIGH - 1, u64::MAX, u64::MAX).encode_owner_key() < cell(HIGH, 1, 1).encode_owner_key()
    );
    Ok(())
}

// check: ELIGORDER-KEY-1
#[test]
fn key_decoders_reject_wrong_width_and_zero_in_every_position() -> Result<(), &'static str> {
    let key = cell(HIGH, HIGH + 1, 17).encode_owner_key();
    for length in 0..key.len() {
        check_eq!(Cell::decode_owner_key(&key[..length]), None);
    }
    check_eq!(Cell::decode_owner_key(&[0; 25]), None);
    for start in [0, 8, 16] {
        let mut bad = key;
        bad[start..start + 8].fill(0);
        check_eq!(Cell::decode_owner_key(&bad), None);
        if start != 0 {
            check_eq!(Order::decode(&bad[8..]), None);
        }
    }
    let order_key = &key[8..];
    for length in 0..order_key.len() {
        check_eq!(Order::decode(&order_key[..length]), None);
    }
    let mut trailing = order_key.to_vec();
    trailing.push(7);
    check_eq!(Order::decode(&trailing), None);
    Ok(())
}

// check: ELIGORDER-ADMIT-1, ELIGORDER-NEXT-1, ELIGORDER-RESUME-1
#[test]
fn older_clear_and_callback_edits_keep_selected_owner() -> Result<(), &'static str> {
    let first = cell(HIGH, HIGH - 1, 100);
    let other_first = cell(1, HIGH, 1);
    let cancelled = cell(HIGH, HIGH, 2);
    let other_second = cell(1, HIGH, 3);
    let last = cell(HIGH, HIGH, 4);
    let through = last.order;
    let mut rows = vec![other_second, cancelled, last, first, other_first];

    let job = Job::admit(through, id(3), |bound| {
        check_eq!(bound, through);
        vat_index(&rows, bound)
    })
    .map_err(|_| FAILED)?
    .ok_or(FAILED)?;
    check_eq!(job.owner(), first.owner);
    check_eq!(job.remaining(), 3);

    let (selected, job) = job
        .next(|range| {
            check_eq!(range.owner, first.owner);
            check_eq!(range.after, None);
            check_eq!(range.through, through);
            owner_index(&rows, range)
        })
        .map_err(|_| FAILED)?
        .ok_or(FAILED)?;
    check_eq!(selected, first);
    check_eq!(job.remaining(), 2);

    // The caller consumes the selection before Call. The callback cancels
    // another cell of the same owner and adds a cell beyond admission.
    let later = cell(HIGH, HIGH, 5);
    rows.retain(|row| *row != selected && *row != cancelled);
    rows.push(later);
    let job = Job::decode(&job.encode()).ok_or(FAILED)?;
    let (selected, job) = job
        .next(|range| {
            check_eq!(range.owner, first.owner);
            check_eq!(range.after, Some(first.order));
            check_eq!(range.through, through);
            owner_index(&rows, range)
        })
        .map_err(|_| FAILED)?
        .ok_or(FAILED)?;
    check_eq!(selected, last);
    let encoded_at_cutoff = job.encode();
    let job = Job::decode(&encoded_at_cutoff).ok_or(FAILED)?;
    check_eq!(job.encode(), encoded_at_cutoff);
    rows.retain(|row| *row != selected);
    check!(
        job.next(|range| owner_index(&rows, range))
            .map_err(|_| FAILED)?
            .is_none()
    );

    let next = Job::admit(through, id(1), |bound| vat_index(&rows, bound))
        .map_err(|_| FAILED)?
        .ok_or(FAILED)?;
    check_eq!(next.owner(), other_first.owner);
    let (selected, spent) = next
        .next(|range| owner_index(&rows, range))
        .map_err(|_| FAILED)?
        .ok_or(FAILED)?;
    check_eq!(selected, other_first);
    let spent = Job::decode(&spent.encode()).ok_or(FAILED)?;
    check_eq!(spent.remaining(), 0);
    let mut sought = false;
    check!(
        spent
            .next::<&str>(|_| {
                sought = true;
                Ok(None)
            })
            .map_err(|_| FAILED)?
            .is_none()
    );
    check!(!sought);
    Ok(())
}

// check: ELIGORDER-ADMIT-1, ELIGORDER-NEXT-1
#[test]
fn seek_failure_and_wrong_scope_cannot_yield_a_continuation() -> Result<(), &'static str> {
    let first = cell(12, 5, 1);
    let through = order(5, 2);
    check!(matches!(
        Job::admit::<&str>(through, id(2), |_| Err("vat index read")),
        Err(QueryError::Index("vat index read"))
    ));
    check!(matches!(
        Job::admit::<&str>(through, id(2), |_| Ok(Some(cell(12, 6, 1)))),
        Err(QueryError::OutsideScope)
    ));
    check!(
        Job::admit::<&str>(through, id(2), |_| Ok(None))
            .map_err(|_| FAILED)?
            .is_none()
    );

    let job = Job::admit::<&str>(through, id(2), |_| Ok(Some(first)))
        .map_err(|_| FAILED)?
        .ok_or(FAILED)?;
    check!(matches!(
        job.next::<&str>(|_| Err("owner index read")),
        Err(QueryError::Index("owner index read"))
    ));
    let (_, job) = job
        .next::<&str>(|_| Ok(Some(first)))
        .map_err(|_| FAILED)?
        .ok_or(FAILED)?;
    for unexpected in [cell(13, 5, 2), cell(12, 5, 3), first, cell(12, 4, 99)] {
        let retry = Job::decode(&job.encode()).ok_or(FAILED)?;
        check!(matches!(
            retry.next::<&str>(|_| Ok(Some(unexpected))),
            Err(QueryError::OutsideScope)
        ));
    }
    Ok(())
}

// check: ELIGORDER-ADMIT-1, ELIGORDER-NEXT-1
#[test]
fn readmit_by_global_ordinal_within_one_input() -> Result<(), &'static str> {
    let mut rows = [
        cell(8, 15, 1),
        cell(3, 15, 2),
        cell(8, 15, 3),
        cell(3, 15, 4),
    ]
    .to_vec();
    let through = Order::end_of(id(15));
    let first = Job::admit(through, id(1), |bound| vat_index(&rows, bound))
        .map_err(|_| FAILED)?
        .ok_or(FAILED)?;
    check_eq!(first.owner(), id(8));
    let (selected, _) = first
        .next(|range| owner_index(&rows, range))
        .map_err(|_| FAILED)?
        .ok_or(FAILED)?;
    check_eq!(selected, cell(8, 15, 1));
    rows.retain(|row| *row != selected);
    let second = Job::admit(through, id(2), |bound| vat_index(&rows, bound))
        .map_err(|_| FAILED)?
        .ok_or(FAILED)?;
    check_eq!(second.owner(), id(3));
    let (selected, second) = second
        .next(|range| owner_index(&rows, range))
        .map_err(|_| FAILED)?
        .ok_or(FAILED)?;
    check_eq!(selected, cell(3, 15, 2));
    rows.retain(|row| *row != selected);
    let (selected, _) = second
        .next(|range| owner_index(&rows, range))
        .map_err(|_| FAILED)?
        .ok_or(FAILED)?;
    check_eq!(selected, cell(3, 15, 4));
    Ok(())
}

// check: ELIGORDER-RESUME-1
#[test]
fn continuation_wire_format_has_exact_fields_and_rejects_bad_states() -> Result<(), &'static str> {
    let first = cell(HIGH, 3, 19);
    let job = Job::admit::<&str>(order(3, 20), id(HIGH), |_| Ok(Some(first)))
        .map_err(|_| FAILED)?
        .ok_or(FAILED)?;
    let mut expected = [0; 50];
    expected[0] = 1;
    expected[1] = 0x80;
    expected[16] = 3;
    expected[24] = 20;
    expected[25] = 0x80;
    check_eq!(job.encode(), expected);
    check_eq!(Job::decode(&expected).ok_or(FAILED)?.encode(), expected);
    for length in 0..expected.len() {
        check!(Job::decode(&expected[..length]).is_none());
    }
    let mut trailing = expected.to_vec();
    trailing.push(1);
    check!(Job::decode(&trailing).is_none());

    for (offset, value) in [(0, 2), (1, 0), (16, 0), (24, 0), (25, 0), (33, 2), (49, 1)] {
        let mut bad = expected;
        bad[offset] = value;
        check!(Job::decode(&bad).is_none());
    }

    let (_, resumed) = job
        .next::<&str>(|_| Ok(Some(first)))
        .map_err(|_| FAILED)?
        .ok_or(FAILED)?;
    expected[25..33].copy_from_slice(&((1u64 << 63) - 1).to_be_bytes());
    expected[33] = 1;
    expected[41] = 3;
    expected[49] = 19;
    check_eq!(resumed.encode(), expected);
    check_eq!(Job::decode(&expected).ok_or(FAILED)?.encode(), expected);
    for (offset, value) in [(33, 0), (41, 0), (41, 4), (49, 0), (49, 21)] {
        let mut bad = expected;
        bad[offset] = value;
        check!(Job::decode(&bad).is_none());
    }
    Ok(())
}
