#![forbid(unsafe_code)]

use pigiron_map_order_index::{Edit, Mutation, Node, OrderError, successor, update};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound::{Excluded, Unbounded};

type Key = (u8, u64);
type Records = BTreeMap<Key, u16>;
type Verdict = Result<(), &'static str>;

const ROOT: Key = (0, 0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ReadFailure(u8, &'static str);

#[derive(Default)]
struct Trace(Vec<(Key, Option<u16>)>);

impl Trace {
    fn read(
        &mut self,
        records: &Records,
        fail: Option<(Key, ReadFailure)>,
        node: Node,
    ) -> Result<Option<u16>, ReadFailure> {
        let key = (node.depth, node.prefix);
        let mask = records.get(&key).copied();
        if let Some((failed_key, error)) = fail {
            if key == failed_key {
                self.0.push((key, None));
                return Err(error);
            }
        }
        self.0.push((key, mask));
        Ok(mask)
    }

    fn valid(&self, limit: usize) -> bool {
        if self.0.first().map(|event| event.0) != Some(ROOT) || self.0.len() > limit {
            return false;
        }
        let mut seen = Records::new();
        for &((depth, prefix), mask) in &self.0 {
            let key = (depth, prefix);
            if depth > 15 || seen.contains_key(&key) {
                return false;
            }
            if key != ROOT {
                if depth == 0 {
                    return false;
                }
                let parent = (depth - 1, prefix / 16);
                let child_bit = 1u16 << (prefix % 16);
                if !seen.get(&parent).is_some_and(|mask| mask & child_bit != 0) {
                    return false;
                }
            }
            seen.insert(key, mask.unwrap_or(0));
        }
        true
    }
}

fn require(condition: bool) -> Verdict {
    if condition {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

// Build masks by projecting every ordered-set member onto its hexadecimal prefixes.
fn records_for(live: &BTreeSet<u64>) -> Records {
    let mut records = Records::new();
    for &position in live {
        let mut prefix = 0;
        let mut depth = 0;
        for byte in position.to_be_bytes() {
            for digit in [byte / 16, byte % 16] {
                *records.entry((depth, prefix)).or_default() |= 1u16 << digit;
                prefix = prefix * 16 + u64::from(digit);
                depth += 1;
            }
        }
    }
    records
}

fn check_next(live: &BTreeSet<u64>, records: &Records, cursor: Option<u64>) -> Verdict {
    let expected = match cursor {
        None => live.first().copied(),
        Some(position) => live.range((Excluded(position), Unbounded)).next().copied(),
    };
    let mut trace = Trace::default();
    let actual = successor(!live.is_empty(), cursor, |node| {
        trace.read(records, None, node)
    });
    require(actual == Ok(expected) && trace.valid(31))
}

fn check_mutation(
    live: &mut BTreeSet<u64>,
    records: &mut Records,
    position: u64,
    mutation: Mutation,
) -> Verdict {
    let mut trace = Trace::default();
    let actual = update(!live.is_empty(), position, mutation, |node| {
        trace.read(records, None, node)
    });
    require(trace.valid(16))?;

    let error = match mutation {
        Mutation::Insert if !live.insert(position) => Some(OrderError::AlreadyPresent),
        Mutation::Delete if !live.remove(&position) => Some(OrderError::Absent),
        _ => None,
    };
    if let Some(error) = error {
        return require(actual == Err(error) && *records == records_for(live));
    }

    let desired = records_for(live);
    let keys: BTreeSet<_> = records.keys().chain(desired.keys()).copied().collect();
    let expected: Vec<_> = keys
        .into_iter()
        .filter(|key| records.get(key) != desired.get(key))
        .map(|(depth, prefix)| Edit {
            node: Node { depth, prefix },
            mask: desired.get(&(depth, prefix)).copied(),
        })
        .collect();
    let Ok(edits) = actual else {
        return Err("specgraph assertion");
    };
    require(edits.len() <= 16 && edits == expected)?;
    for Edit { node, mask } in edits {
        let key = (node.depth, node.prefix);
        match mask {
            Some(mask) => {
                records.insert(key, mask);
            }
            None => {
                records.remove(&key);
            }
        }
    }
    require(*records == desired)
}

// check: MAP-ORDER-NEXT-1, MAP-ORDER-RECORD-1, MAP-ORDER-WORK-1
#[test]
fn successors_at_unsigned_and_nibble_boundaries() -> Result<(), &'static str> {
    let live = BTreeSet::from([0, 15, 16, 255, 256, u64::MAX]);
    let records = records_for(&live);
    check_next(&live, &records, None)?;
    for position in live.iter().copied().chain([1, 14, 254, 257]) {
        check_next(&live, &records, Some(position))?;
    }
    let empty = BTreeSet::new();
    for cursor in [None, Some(0), Some(u64::MAX)] {
        check_next(&empty, &Records::new(), cursor)?;
    }
    Ok(())
}

// check: MAP-ORDER-NEXT-1, MAP-ORDER-RECORD-1, MAP-ORDER-WORK-1
#[test]
fn sparse_and_dense_successors_and_exhaustion_have_bounded_reads() -> Result<(), &'static str> {
    for (live, cursor) in [
        (BTreeSet::from([0, 1, 1 << 63]), 1),
        ((0..4096).chain([1 << 63]).collect(), 1),
        (BTreeSet::from([0, 1 << 60]), 0),
        (BTreeSet::from([0]), (1 << 63) - 1),
        (BTreeSet::from([(1 << 63) - 2]), (1 << 63) - 1),
        (BTreeSet::from([0, (1 << 63) - 2]), (1 << 63) - 1),
    ] {
        check_next(&live, &records_for(&live), Some(cursor))?;
    }
    Ok(())
}

// check: MAP-ORDER-UPDATE-1, MAP-ORDER-RECORD-1, MAP-ORDER-WORK-1
#[test]
fn ordered_edits_create_share_prune_and_remove_paths() -> Result<(), &'static str> {
    use Mutation::{Delete, Insert};
    let mut live = BTreeSet::new();
    let mut records = Records::new();
    for (position, mutation) in [
        (0, Delete),
        (0, Insert),
        (1, Insert),
        (1, Insert),
        (0, Delete),
        (0, Delete),
        (1, Delete),
        (u64::MAX, Insert),
        (u64::MAX, Delete),
        (0x1000, Insert),
        (0x10ff, Insert),
        (0x2000, Insert),
        (0x10ff, Delete),
        (0x1000, Delete),
        (0x2000, Delete),
    ] {
        check_mutation(&mut live, &mut records, position, mutation)?;
    }
    Ok(())
}

// check: MAP-ORDER-RECORD-1, MAP-ORDER-WORK-1
#[test]
fn root_presence_and_nonzero_mask_are_checked_on_every_call() -> Result<(), &'static str> {
    for (nonempty, records) in [
        (true, Records::new()),
        (false, Records::from([(ROOT, 1)])),
        (true, Records::from([(ROOT, 0)])),
        (false, Records::from([(ROOT, 0)])),
    ] {
        for cursor in [None, Some(0), Some(u64::MAX)] {
            let mut trace = Trace::default();
            let result = successor(nonempty, cursor, |node| trace.read(&records, None, node));
            require(result == Err(OrderError::Corrupt) && trace.valid(31))?;
        }
        for mutation in [Mutation::Insert, Mutation::Delete] {
            let mut trace = Trace::default();
            let result = update(nonempty, 0, mutation, |node| {
                trace.read(&records, None, node)
            });
            require(result == Err(OrderError::Corrupt) && trace.valid(16))?;
        }
    }
    Ok(())
}

// check: MAP-ORDER-RECORD-1, MAP-ORDER-WORK-1
#[test]
fn required_children_must_exist_and_have_nonzero_masks() -> Result<(), &'static str> {
    let position = 0xfedc_ba98_7654_3210;
    let original = records_for(&BTreeSet::from([position]));
    for key in original.keys().copied().filter(|key| *key != ROOT) {
        for malformed_mask in [None, Some(0)] {
            let mut records = original.clone();
            match malformed_mask {
                None => {
                    records.remove(&key);
                }
                Some(mask) => {
                    records.insert(key, mask);
                }
            }
            for cursor in [None, Some(position - 1)] {
                let mut trace = Trace::default();
                let result = successor(true, cursor, |node| trace.read(&records, None, node));
                require(result == Err(OrderError::Corrupt) && trace.valid(31))?;
            }
            for mutation in [Mutation::Insert, Mutation::Delete] {
                let mut trace = Trace::default();
                let result = update(true, position, mutation, |node| {
                    trace.read(&records, None, node)
                });
                require(result == Err(OrderError::Corrupt) && trace.valid(16))?;
            }
        }
    }
    Ok(())
}

// check: MAP-ORDER-RECORD-1, MAP-ORDER-WORK-1
#[test]
fn read_error_payloads_survive_root_and_descendant_failures() -> Result<(), &'static str> {
    let position = 0x1234_5678_9abc_def0;
    let records = records_for(&BTreeSet::from([position]));
    for key in records.keys().copied() {
        let error = ReadFailure(key.0, "injected read failure");
        let failure = Some((key, error));
        let mut cursors = vec![None, Some(position - 1)];
        if key == ROOT {
            cursors.push(Some(u64::MAX));
        }
        for cursor in cursors {
            let mut trace = Trace::default();
            let result = successor(true, cursor, |node| trace.read(&records, failure, node));
            require(result == Err(OrderError::Read(error)) && trace.valid(31))?;
        }
        for mutation in [Mutation::Insert, Mutation::Delete] {
            let mut trace = Trace::default();
            let result = update(true, position, mutation, |node| {
                trace.read(&records, failure, node)
            });
            require(result == Err(OrderError::Read(error)) && trace.valid(16))?;
        }
    }
    Ok(())
}

fn random(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

// check: MAP-ORDER-NEXT-1, MAP-ORDER-UPDATE-1, MAP-ORDER-RECORD-1, MAP-ORDER-WORK-1
#[test]
fn fixed_seed_sequences_match_ordered_set_across_generation_changes() -> Result<(), &'static str> {
    let mut positions = vec![0, u64::MAX];
    for exponent in 0..16 {
        let boundary = 16u64.pow(exponent);
        positions.extend([boundary - 1, boundary, boundary + 1]);
    }
    let mut state = 0x83ba_7dfe_93e2_4591;
    for _ in 0..64 {
        positions.push(random(&mut state));
    }

    let mut live = BTreeSet::new();
    let mut records = Records::new();
    for &position in &positions {
        check_mutation(&mut live, &mut records, position, Mutation::Insert)?;
        check_next(&live, &records, Some(position - u64::from(position != 0)))?;
    }

    let mut cursor = Some(16);
    for step in 0..768 {
        if step % 192 == 0 {
            live.clear();
            records.clear();
            check_next(&live, &records, cursor)?;
            let position = cursor.unwrap_or(0).saturating_add(1);
            check_mutation(&mut live, &mut records, position, Mutation::Insert)?;
            check_next(&live, &records, cursor)?;
        }
        let index = (random(&mut state) % positions.len() as u64) as usize;
        let position = positions[index];
        match random(&mut state) % 4 {
            0 => check_mutation(&mut live, &mut records, position, Mutation::Insert)?,
            1 => check_mutation(&mut live, &mut records, position, Mutation::Delete)?,
            2 => cursor = Some(position),
            _ => cursor = Some(random(&mut state)),
        }
        check_next(&live, &records, cursor)?;
        if step % 31 == 0 {
            check_next(&live, &records, None)?;
        }
    }
    Ok(())
}
