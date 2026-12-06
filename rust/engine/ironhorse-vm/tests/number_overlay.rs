#![forbid(unsafe_code)]

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    convert::Infallible,
    rc::Rc,
};

use ironhorse_vm::{
    trial_map::{
        successor::{
            Base, Edit, Effect, Error, Group, Header, Inventory, Order, Refusal, Row, Scope,
            Source, SourceFault,
        },
        TrialMapKey,
    },
    Kind, Payload, Slot, SlotIndex,
};

const EPOCH: u64 = 42;
const TERMINAL: u64 = i64::MAX as u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Seek {
    Point,
    Lower(u64),
    Previous(u64),
    Following(u64),
}

#[derive(Clone, Copy)]
enum Fault {
    Stale,
    Unavailable,
    WrongKey,
    WrongScope,
    TooEarly,
    LinkedValue,
    BadNeighbor,
}

#[derive(Default)]
struct Index {
    points: BTreeMap<TrialMapKey, u64>,
    ordered: BTreeMap<u64, Row>,
}

struct Fixture {
    headers: Vec<Header>,
    indexes: BTreeMap<(u64, u64), Index>,
    seeks: RefCell<Vec<Seek>>,
    fault: Cell<Option<Fault>>,
    reference_checks: Cell<u32>,
    live_reference: Cell<Option<SlotIndex>>,
    live_key_reference: Cell<Option<SlotIndex>>,
}

impl Fixture {
    fn new(headers: &[Header], rows: Vec<Row>) -> Rc<Self> {
        // Build offline. Only the independent expected-order model may scan.
        let mut indexes = BTreeMap::new();
        for header in headers {
            let scope = header.scope;
            indexes.insert((scope.namespace, scope.generation), Index::default());
        }
        for row in rows {
            let scope = row.order.scope;
            let index = indexes
                .get_mut(&(scope.namespace, scope.generation))
                .unwrap();
            assert!(index
                .points
                .insert(row.canonical_key, row.order.ordinal)
                .is_none());
            assert!(index.ordered.insert(row.order.ordinal, row).is_none());
        }
        Rc::new(Self {
            headers: headers.to_vec(),
            indexes,
            seeks: RefCell::default(),
            fault: Cell::new(None),
            reference_checks: Cell::new(0),
            live_reference: Cell::new(None),
            live_key_reference: Cell::new(None),
        })
    }

    fn start(&self, base: Base, seek: Seek) -> Result<(), SourceFault> {
        self.seeks.borrow_mut().push(seek);
        if base.epoch != EPOCH
            || !self.headers.contains(&base.header)
            || matches!(self.fault.get(), Some(Fault::Stale))
        {
            return Err(SourceFault::StaleBase);
        }
        if matches!(self.fault.get(), Some(Fault::Unavailable)) {
            return Err(SourceFault::Unavailable);
        }
        Ok(())
    }

    fn scoped(&self, base: Base) -> &Index {
        let scope = base.header.scope;
        &self.indexes[&(scope.namespace, scope.generation)]
    }

    fn select(&self, row: Option<&Row>, lower: Option<u64>) -> Result<Option<Row>, SourceFault> {
        let Some(mut row) = row.copied() else {
            return Ok(None);
        };
        if let Payload::Reference(index) = row.key.value {
            self.reference_checks.set(self.reference_checks.get() + 1);
            if self.live_key_reference.get() != Some(index) {
                return Err(SourceFault::Corrupt);
            }
        }
        if let Payload::Reference(index) = row.value.value {
            self.reference_checks.set(self.reference_checks.get() + 1);
            if self.live_reference.get() != Some(index) {
                return Err(SourceFault::Corrupt);
            }
        }
        match self.fault.get() {
            Some(Fault::WrongKey) => row.canonical_key = number_key(777.0),
            Some(Fault::WrongScope) => row.order.scope.generation += 1,
            Some(Fault::TooEarly) => row.order.ordinal = lower.unwrap() - 1,
            Some(Fault::LinkedValue) => row.value.next = SlotIndex(8),
            _ => {}
        }
        Ok(Some(row))
    }

    fn take_seeks(&self) -> Vec<Seek> {
        self.seeks.take()
    }
}

impl Source for Fixture {
    fn by_key(&self, base: Base, key: TrialMapKey) -> Result<Option<Row>, SourceFault> {
        self.start(base, Seek::Point)?;
        let index = self.scoped(base);
        self.select(index.points.get(&key).map(|o| &index.ordered[o]), None)
    }

    fn at_or_after(&self, base: Base, q: u64) -> Result<Option<Row>, SourceFault> {
        self.start(base, Seek::Lower(q))?;
        self.select(
            self.scoped(base)
                .ordered
                .range(q..)
                .next()
                .map(|(_, row)| row),
            Some(q),
        )
    }

    fn predecessor(&self, base: Base, ordinal: u64) -> Result<Option<Order>, SourceFault> {
        self.start(base, Seek::Previous(ordinal))?;
        if matches!(self.fault.get(), Some(Fault::BadNeighbor)) {
            return Ok(Some(Order {
                scope: base.header.scope,
                ordinal,
            }));
        }
        Ok(self
            .scoped(base)
            .ordered
            .range(..ordinal)
            .next_back()
            .map(|(&ordinal, _)| Order {
                scope: base.header.scope,
                ordinal,
            }))
    }

    fn successor(&self, base: Base, ordinal: u64) -> Result<Option<Order>, SourceFault> {
        self.start(base, Seek::Following(ordinal))?;
        Ok(self
            .scoped(base)
            .ordered
            .range((
                std::ops::Bound::Excluded(ordinal),
                std::ops::Bound::Unbounded,
            ))
            .next()
            .map(|(&ordinal, _)| Order {
                scope: base.header.scope,
                ordinal,
            }))
    }
}

fn number_key(n: f64) -> TrialMapKey {
    let bits = if n == 0.0 {
        0
    } else if n.is_nan() {
        0x7ff8_0000_0000_0000
    } else {
        n.to_bits()
    };
    let mut bytes = [0; 9];
    bytes[1..].copy_from_slice(&bits.to_be_bytes());
    bytes
}

fn header(owner: u32, count: u32, next_ordinal: u64) -> Header {
    Header {
        owner,
        count,
        next_ordinal,
        scope: Scope {
            namespace: u64::from(owner) + 100,
            generation: 3,
        },
    }
}

fn row(header: Header, ordinal: u64, key: i32, value: Slot) -> Row {
    Row {
        order: Order {
            scope: header.scope,
            ordinal,
        },
        canonical_key: number_key(f64::from(key)),
        key: Slot::integer(key),
        value,
    }
}

fn inventory(rows: u64) -> Inventory {
    Inventory {
        rows,
        bytes: 65 * rows,
    }
}

fn attach(source: &Rc<Fixture>, rows: u64) -> Group {
    Group::new(source.clone(), EPOCH, &source.headers, inventory(rows)).unwrap()
}

fn apply(group: &mut Group, owner: u32, edit: Edit, expected_raw: u64) -> Effect {
    let mut debits = Vec::new();
    let effect = group
        .edit(owner, edit, |charge| {
            debits.push(charge);
            Ok::<_, Infallible>(())
        })
        .unwrap();
    assert_eq!(debits, [expected_raw]);
    effect
}

fn set(key: i32, value: Slot) -> Edit {
    Edit::Set {
        key: Slot::integer(key),
        value,
    }
}

fn delete(key: i32) -> Edit {
    Edit::Delete {
        key: Slot::integer(key),
    }
}

fn assert_view(group: &Group, h: Header, oracle: &BTreeMap<u64, Row>, qs: &[u64]) {
    assert_eq!(group.header(h.owner).unwrap(), h);
    for (&order, entry) in oracle {
        assert_eq!(entry.order.ordinal, order);
        assert_eq!(group.point(h.owner, entry.key).unwrap(), Some(*entry));
    }
    for &q in qs {
        assert_eq!(
            group.next(h.owner, q).unwrap(),
            oracle.range(q..).next().map(|(_, r)| *r),
            "cursor {q}"
        );
    }
}

#[test]
fn sparse_masks_deltas_and_fresh_group_match_an_ordered_model() {
    let original = header(7, 5, 120);
    let seed: Vec<_> = [2, 9, 50, 70, 99]
        .into_iter()
        .map(|n| row(original, n, n as i32, Slot::integer(n as i32)))
        .collect();
    let source = Fixture::new(&[original], seed.clone());
    let qs = [
        0, 2, 3, 8, 9, 10, 49, 50, 51, 69, 70, 98, 99, 119, 120, 121, 122, TERMINAL,
    ];
    for (first, second) in [(9, 50), (50, 9)] {
        let mut group = attach(&source, 5);
        let mut expected = original;
        let mut live: BTreeMap<_, _> = seed.iter().map(|r| (r.order.ordinal, *r)).collect();
        assert_view(&group, expected, &live, &qs);
        source.take_seeks();
        assert_eq!(
            apply(&mut group, 7, set(2, Slot::integer(200)), 32_797),
            Effect::Replaced
        );
        live.get_mut(&2).unwrap().value = Slot::integer(200);
        for (key, predecessor, successor) in [
            (
                first,
                if first == 9 { 2 } else { 9 },
                if first == 9 { 50 } else { 70 },
            ),
            (
                second,
                if second == 9 { 2 } else { 9 },
                if second == 9 { 50 } else { 70 },
            ),
            (99, 70, 120),
            (70, 50, 99),
        ] {
            source.take_seeks();
            assert_eq!(
                apply(&mut group, 7, delete(key), 32_777),
                Effect::Deleted(true)
            );
            let ordinal = key as u64;
            let seeks = source.take_seeks();
            assert_eq!(seeks.len(), 3);
            for seek in [
                Seek::Point,
                Seek::Previous(ordinal),
                Seek::Following(ordinal),
            ] {
                assert!(seeks.contains(&seek));
            }
            live.remove(&ordinal);
            expected.count -= 1;
            assert_view(&group, expected, &live, &qs);
            source.take_seeks();
            let expected_ordinal = match key {
                9 | 50 if key == second => Some(70),
                99 => Some(70),
                70 => None,
                50 => Some(9),
                _ => Some(successor),
            };
            assert_eq!(
                group.next(7, 3).unwrap().map(|r| r.order.ordinal),
                expected_ordinal,
                "after removing {key} between {predecessor} and {successor}"
            );
            let seeks = source.take_seeks();
            assert!(seeks.len() <= 1);
            if key == second {
                assert_eq!(seeks, [Seek::Lower(70)]);
            }
            if key == 70 {
                assert!(seeks.is_empty());
            }
        }
        assert_eq!(
            apply(&mut group, 7, set(9, Slot::boolean(true)), 49_201),
            Effect::Inserted
        );
        source.take_seeks();
        assert_eq!(
            apply(&mut group, 7, delete(9), 32_777),
            Effect::Deleted(true)
        );
        assert_eq!(group.point(7, Slot::integer(9)).unwrap(), None);
        assert!(source.take_seeks().is_empty());
        assert_eq!(
            apply(&mut group, 7, set(9, Slot::undefined()), 49_201),
            Effect::Inserted
        );
        live.insert(121, row(expected, 121, 9, Slot::undefined()));
        expected.next_ordinal = 122;
        expected.count = 2;
        assert_view(&group, expected, &live, &qs);
        source.take_seeks();
        let deltas = group.deltas();
        assert!(source.take_seeks().is_empty());
        assert_eq!(deltas.len(), 1);
        let delta = &deltas[0];
        assert_eq!(
            delta.base,
            Base {
                epoch: EPOCH,
                header: original
            }
        );
        assert_eq!(delta.header, expected);
        assert_eq!(
            delta.deletes.iter().map(|r| r.ordinal).collect::<Vec<_>>(),
            [9, 50, 70, 99]
        );
        assert!(delta.deletes.iter().all(|o| o.scope == original.scope));
        assert_eq!(delta.puts, live.values().copied().collect::<Vec<_>>());
        assert_eq!(group.projected_inventory(), inventory(2));
        let mut committed: BTreeMap<_, _> = seed.iter().map(|r| (r.order.ordinal, *r)).collect();
        for order in &delta.deletes {
            assert!(committed.remove(&order.ordinal).is_some());
        }
        for put in &delta.puts {
            committed.insert(put.order.ordinal, *put);
        }
        assert_eq!(committed, live);
        let rebased = Fixture::new(&[expected], committed.values().copied().collect());
        assert_view(&attach(&rebased, 2), expected, &live, &qs);

        assert_eq!(
            apply(&mut group, 7, delete(2), 32_777),
            Effect::Deleted(true)
        );
        source.take_seeks();
        assert_eq!(group.next(7, 0).unwrap(), live.get(&121).copied());
        assert!(source.take_seeks().is_empty());
        assert_eq!(
            apply(&mut group, 7, Edit::Clear, 16_392),
            Effect::Cleared(true)
        );
        let clear = group.deltas();
        assert_eq!(
            clear[0].header.scope.generation,
            original.scope.generation + 1
        );
        assert_eq!(clear[0].header.next_ordinal, 122);
        assert!(clear[0].deletes.is_empty() && clear[0].puts.is_empty());
        assert_eq!(group.projected_inventory(), inventory(5));
    }
}

#[test]
fn selected_corruption_and_source_faults_preserve_state() {
    let h = header(7, 2, 18);
    let source = Fixture::new(
        &[h],
        vec![row(h, 4, 3, Slot::undefined()), row(h, 12, 4, Slot::null())],
    );
    let mut group = attach(&source, 2);
    for (fault, error) in [
        (Fault::Stale, SourceFault::StaleBase),
        (Fault::Unavailable, SourceFault::Unavailable),
        (Fault::WrongKey, SourceFault::Corrupt),
        (Fault::WrongScope, SourceFault::Corrupt),
        (Fault::LinkedValue, SourceFault::Corrupt),
    ] {
        source.fault.set(Some(fault));
        assert_eq!(group.point(7, Slot::integer(3)), Err(Error::Source(error)));
        assert_eq!(group.next(7, 3), Err(Error::Source(error)));
        let calls = group.mutator_calls();
        assert_eq!(
            group.edit(7, delete(3), |_| -> Result<(), ()> {
                panic!("source failure admitted")
            }),
            Err(Error::Source(error))
        );
        assert_eq!(group.mutator_calls(), calls + 1);
        assert_eq!(group.header(7).unwrap(), h);
        assert!(group.deltas().is_empty());
        assert_eq!(group.projected_inventory(), inventory(2));
    }
    source.fault.set(Some(Fault::TooEarly));
    assert_eq!(group.next(7, 3), Err(Error::Source(SourceFault::Corrupt)));
    source.fault.set(Some(Fault::BadNeighbor));
    assert_eq!(
        group.edit(7, delete(3), |_| -> Result<(), ()> {
            panic!("invalid neighbor admitted")
        }),
        Err(Error::Source(SourceFault::Corrupt))
    );
    source.fault.set(None);
    let previous_calls = group.mutator_calls();
    for (edit, raw) in [
        (delete(3), 32_777),
        (Edit::Clear, 16_400),
        (set(4, Slot::boolean(true)), 32_797),
        (set(8, Slot::null()), 49_201),
    ] {
        assert_eq!(
            group.edit(7, edit, |debit| {
                assert_eq!(raw, debit);
                Err("fuel")
            }),
            Err(Error::Admission("fuel"))
        );
        assert_eq!(group.header(7).unwrap(), h);
        assert!(group.deltas().is_empty());
        assert_eq!(group.projected_inventory(), inventory(2));
        assert_eq!(group.next(7, 0).unwrap().unwrap().order.ordinal, 4);
        assert_eq!(
            group.point(7, Slot::integer(4)).unwrap().unwrap().value,
            Slot::null()
        );
    }
    assert_eq!(group.mutator_calls(), previous_calls + 4);
}

#[test]
fn number_keys_undefined_and_reference_projection() {
    let h = header(7, 1, 10);
    let reference = Slot::of(Kind::Reference, Payload::Reference(SlotIndex(99)));
    let source = Fixture::new(&[h], vec![row(h, 4, 3, reference)]);
    let mut group = attach(&source, 1);
    assert_eq!(
        group.point(7, Slot::integer(3)),
        Err(Error::Source(SourceFault::Corrupt))
    );
    source.live_reference.set(Some(SlotIndex(99)));
    assert_eq!(
        group.point(7, Slot::integer(3)).unwrap().unwrap().value,
        reference
    );
    assert_eq!(group.next(7, 4).unwrap().unwrap().value, reference);
    assert_eq!(source.reference_checks.get(), 3);
    source.take_seeks();
    let before = group.mutator_calls();
    assert_eq!(
        group.edit(7, Edit::Delete { key: reference }, |_| -> Result<(), ()> {
            panic!("reference key admitted")
        }),
        Err(Error::Refused(Refusal::Key))
    );
    assert_eq!(
        group.edit(7, set(10, Slot::uninitialized()), |_| -> Result<(), ()> {
            panic!("invalid value admitted")
        }),
        Err(Error::Refused(Refusal::Value))
    );
    assert_eq!(group.mutator_calls(), before);
    assert!(source.take_seeks().is_empty());

    let zero = Slot::number(-0.0);
    assert_eq!(
        apply(
            &mut group,
            7,
            Edit::Set {
                key: zero,
                value: Slot::undefined()
            },
            49_201
        ),
        Effect::Inserted
    );
    let stored = group.point(7, Slot::integer(0)).unwrap().unwrap();
    assert!(
        matches!(stored.key.value, Payload::Integer(0))
            || stored.key.as_number().is_some_and(|n| n.to_bits() == 0)
    );
    assert_eq!(stored.canonical_key, [0; 9]);
    assert_eq!(stored.value, Slot::undefined());
    assert_eq!(group.point(7, Slot::integer(90)).unwrap(), None);
    assert_eq!(
        apply(&mut group, 7, set(0, reference), 32_797),
        Effect::Replaced
    );
    let replaced = group.point(7, zero).unwrap().unwrap();
    assert_eq!(replaced.key, stored.key);
    assert_eq!(replaced.order, stored.order);
    assert_eq!(replaced.value, reference);
    assert_eq!(source.reference_checks.get(), 3);

    let mut nan_a = Slot::number(f64::NAN);
    let mut nan_b = nan_a;
    nan_a.value = Payload::Number(f64::from_bits(0x7ff8_0000_0000_0011));
    nan_b.value = Payload::Number(f64::from_bits(0xfff8_0000_0000_0022));
    assert_eq!(
        apply(
            &mut group,
            7,
            Edit::Set {
                key: nan_a,
                value: Slot::boolean(false)
            },
            49_201
        ),
        Effect::Inserted
    );
    let canonical = group.point(7, nan_b).unwrap().unwrap();
    assert_eq!(
        canonical.key.as_number().unwrap().to_bits(),
        0x7ff8_0000_0000_0000
    );
    assert_eq!(canonical.canonical_key, number_key(f64::NAN));
    assert_eq!(
        apply(
            &mut group,
            7,
            Edit::Set {
                key: nan_b,
                value: Slot::boolean(true)
            },
            32_797
        ),
        Effect::Replaced
    );
    assert_eq!(
        group.point(7, nan_a).unwrap().unwrap().order,
        canonical.order
    );

    source.take_seeks();
    assert_eq!(
        apply(&mut group, 7, Edit::Clear, 16_408),
        Effect::Cleared(true)
    );
    source.fault.set(Some(Fault::Stale));
    assert_eq!(group.point(7, Slot::integer(3)).unwrap(), None);
    assert_eq!(group.next(7, 0).unwrap(), None);
    assert_eq!(
        apply(&mut group, 7, set(3, reference), 49_201),
        Effect::Inserted
    );
    assert_eq!(
        group.point(7, Slot::integer(3)).unwrap().unwrap().value,
        reference
    );
    assert!(source.take_seeks().is_empty());
    assert_eq!(group.projected_inventory(), inventory(2));
    assert_eq!(group.deltas()[0].puts[0].order.ordinal, 12);
    assert_eq!(source.reference_checks.get(), 3);
}

#[test]
fn terminal_cursor_and_counter_boundaries() {
    let mut h = header(7, 1, TERMINAL);
    h.scope.generation = TERMINAL;
    let source = Fixture::new(&[h], vec![row(h, TERMINAL - 1, 3, Slot::null())]);
    let mut group = attach(&source, 1);
    assert_eq!(
        group.next(7, TERMINAL - 1).unwrap().unwrap().order.ordinal,
        TERMINAL - 1
    );
    source.take_seeks();
    assert_eq!(group.next(7, TERMINAL).unwrap(), None);
    assert_eq!(
        group.next(7, TERMINAL + 1),
        Err(Error::Refused(Refusal::Cursor))
    );
    assert!(source.take_seeks().is_empty());
    for edit in [Edit::Clear, set(4, Slot::null())] {
        assert_eq!(
            group.edit(7, edit, |_| -> Result<(), ()> {
                panic!("terminal edit admitted")
            }),
            Err(Error::Refused(Refusal::Counter))
        );
    }
    assert_eq!(group.mutator_calls(), 2);
    assert_eq!(group.header(7).unwrap(), h);
    assert!(group.deltas().is_empty());
    assert_eq!(
        apply(&mut group, 7, delete(3), 32_777),
        Effect::Deleted(true)
    );
    assert_eq!(
        apply(&mut group, 7, Edit::Clear, 16_384),
        Effect::Cleared(false)
    );
    assert_eq!(group.header(7).unwrap().next_ordinal, TERMINAL);
    assert_eq!(group.header(7).unwrap().scope, h.scope);
}

#[test]
fn aggregate_call_and_delta_byte_caps_and_header_only_update() {
    let a = header(7, 0, 0);
    let b = header(2, 0, 0);
    let source = Fixture::new(&[a, b], Vec::new());
    let mut group = attach(&source, 0);
    for i in 0..1511 {
        assert_eq!(
            apply(
                &mut group,
                if i % 2 == 0 { 7 } else { 2 },
                set(i, Slot::null()),
                49_201
            ),
            Effect::Inserted
        );
    }
    // 1511 * 65 + 2 * 32 == 98,279; the next put costs 65.
    assert_eq!(
        group.edit(2, set(2000, Slot::null()), |_| -> Result<(), ()> {
            panic!("delta byte overflow admitted")
        }),
        Err(Error::Refused(Refusal::DeltaBytes))
    );
    assert_eq!(group.projected_inventory(), inventory(1511));
    assert_eq!(group.point(2, Slot::integer(2000)).unwrap(), None);
    assert_eq!(
        group
            .deltas()
            .iter()
            .map(|d| d.header.owner)
            .collect::<Vec<_>>(),
        [2, 7]
    );
    assert_eq!(
        apply(&mut group, 2, Edit::Clear, 16_384 + 8 * 755),
        Effect::Cleared(true)
    );
    assert_eq!(
        apply(&mut group, 2, set(2000, Slot::null()), 49_201),
        Effect::Inserted
    );
    assert_eq!(
        apply(&mut group, 2, delete(2000), 32_777),
        Effect::Deleted(true)
    );
    assert_eq!(group.deltas()[0].header.next_ordinal, 756);
    assert!(group.deltas()[0].deletes.is_empty() && group.deltas()[0].puts.is_empty());

    let mut counter = attach(&source, 0);
    for i in 0..4096 {
        assert_eq!(
            apply(
                &mut counter,
                if i % 2 == 0 { 7 } else { 2 },
                Edit::Clear,
                16_384
            ),
            Effect::Cleared(false)
        );
    }
    source.take_seeks();
    assert_eq!(
        counter.edit(7, set(5, Slot::null()), |_| -> Result<(), ()> {
            panic!("call overflow admitted")
        }),
        Err(Error::Refused(Refusal::Calls))
    );
    assert_eq!(counter.mutator_calls(), 4096);
    assert!(counter.deltas().is_empty());
    assert!(source.take_seeks().is_empty());

    let mut header_only = attach(&source, 0);
    apply(&mut header_only, 7, set(0, Slot::null()), 49_201);
    apply(&mut header_only, 7, delete(0), 32_777);
    let delta = &header_only.deltas()[0];
    assert_eq!(
        delta.header,
        Header {
            next_ordinal: 1,
            ..a
        }
    );
    assert!(delta.puts.is_empty() && delta.deletes.is_empty());
    assert_eq!(header_only.projected_inventory(), inventory(0));
}

#[test]
fn delta_action_cap_and_long_mask_have_independent_bounds() {
    let fence = 1 << 44;
    let h = header(7, 2050, fence);
    let spacing = 1 << 30;
    let source = Fixture::new(
        &[h],
        (0..2050)
            .map(|k| row(h, u64::try_from(k).unwrap() * spacing + 2, k, Slot::null()))
            .collect(),
    );
    let mut group = attach(&source, 2050);
    for k in 1..=2048 {
        assert_eq!(
            apply(&mut group, 7, delete(k), 32_777),
            Effect::Deleted(true)
        );
    }
    source.take_seeks();
    assert_eq!(group.next(7, 3).unwrap().unwrap().key, Slot::integer(2049));
    assert_eq!(source.take_seeks(), [Seek::Lower(2049 * spacing + 2)]);
    assert_eq!(
        group.edit(7, delete(2049), |_| -> Result<(), ()> {
            panic!("delta row overflow admitted")
        }),
        Err(Error::Refused(Refusal::DeltaRows))
    );
    assert_eq!(group.header(7).unwrap().count, 2);
    assert_eq!(group.deltas()[0].deletes.len(), 2048);
    assert_eq!(group.projected_inventory(), inventory(2));
    assert_eq!(group.next(7, 3).unwrap().unwrap().key, Slot::integer(2049));
    assert_eq!(
        apply(&mut group, 7, Edit::Clear, 16_400),
        Effect::Cleared(true)
    );
    assert_eq!(group.projected_inventory(), inventory(2050));
}

#[test]
fn retained_history_ceiling_and_capacity_are_checked_before_debit() {
    let a = header(7, 1, 10);
    let source = Fixture::new(&[a], vec![row(a, 2, 3, Slot::null())]);
    let mut group = attach(&source, 4_194_304);
    assert!(matches!(
        group.edit(7, set(4, Slot::null()), |_| -> Result<(), ()> {
            panic!("history overflow admitted")
        }),
        Err(Error::Refused(Refusal::HistoryRows | Refusal::HistoryBytes))
    ));
    assert_eq!(
        apply(&mut group, 7, Edit::Clear, 16_392),
        Effect::Cleared(true)
    );
    assert_eq!(group.projected_inventory(), inventory(4_194_304));
    assert!(matches!(
        group.edit(7, set(4, Slot::null()), |_| -> Result<(), ()> {
            panic!("retained history overflow admitted")
        }),
        Err(Error::Refused(Refusal::HistoryRows | Refusal::HistoryBytes))
    ));
    assert_eq!(group.header(7).unwrap().count, 0);

    // The by-key absence is truthful even though the test double omits unrelated rows.
    let full = header(7, 1_004_096, 1_004_096);
    let source = Fixture::new(&[full], Vec::new());
    let mut group = attach(&source, u64::from(full.count));
    assert_eq!(
        group.edit(7, set(4, Slot::null()), |_| -> Result<(), ()> {
            panic!("live capacity overflow admitted")
        }),
        Err(Error::Refused(Refusal::Capacity))
    );
    assert_eq!(group.header(7).unwrap(), full);
}

#[test]
fn malformed_stored_numbers_and_short_inventory_fail_closed() {
    let h = header(7, 1, 1);
    let mut invalid_nan = Slot::number(f64::NAN);
    invalid_nan.value = Payload::Number(f64::from_bits(0x7ff8_0000_0000_0001));
    for (key, value, lookup) in [
        (Slot::number(-0.0), Slot::null(), 0.0),
        (invalid_nan, Slot::null(), f64::NAN),
        (Slot::integer(0), invalid_nan, 0.0),
    ] {
        let item = Row {
            key,
            value,
            canonical_key: number_key(lookup),
            ..row(h, 0, 0, Slot::null())
        };
        let source = Fixture::new(&[h], vec![item]);
        let mut group = attach(&source, 1);
        assert!(matches!(
            group.point(7, key),
            Err(Error::Source(SourceFault::Corrupt))
        ));
        assert!(matches!(
            group.next(7, 0),
            Err(Error::Source(SourceFault::Corrupt))
        ));
        assert!(matches!(
            group.edit(7, Edit::Delete { key }, |_| -> Result<(), ()> {
                panic!("malformed record admitted")
            }),
            Err(Error::Source(SourceFault::Corrupt))
        ));
        assert!(group.deltas().is_empty());
    }
    let source = Fixture::new(&[h], vec![row(h, 0, 0, Slot::number(-0.0))]);
    assert!(matches!(
        Group::new(source.clone(), EPOCH, &[h], inventory(0)),
        Err(Error::Refused(Refusal::HistoryRows))
    ));
    let group = attach(&source, 1);
    let v = group.point(7, Slot::number(-0.0)).unwrap().unwrap().value;
    assert!(matches!(v.value,Payload::Number(n) if n.to_bits()==(-0.0f64).to_bits()));
}

#[test]
fn rejected_clear_keeps_the_other_owner_and_replay_matches() {
    let a = header(7, 2, 2);
    let b = header(8, 0, 0);
    let source = Fixture::new(
        &[a, b],
        vec![row(a, 0, 1, Slot::null()), row(a, 1, 2, Slot::null())],
    );
    let prefix = || {
        let mut g = attach(&source, 4_194_304);
        apply(&mut g, 7, delete(1), 32_777);
        apply(&mut g, 8, set(10, Slot::integer(42)), 49_201);
        g
    };
    let mut g = prefix();
    let before = g.deltas();
    assert!(matches!(
        g.edit(7, Edit::Clear, |_| -> Result<(), ()> {
            panic!("over-cap clear admitted")
        }),
        Err(Error::Refused(Refusal::HistoryRows | Refusal::HistoryBytes))
    ));
    assert_eq!(g.deltas(), before);
    assert_eq!(g.next(7, 0).unwrap().unwrap().order.ordinal, 1);
    assert_eq!(
        g.point(8, Slot::integer(10)).unwrap().unwrap().value,
        Slot::integer(42)
    );
    apply(&mut g, 8, Edit::Clear, 16_392);
    apply(&mut g, 7, Edit::Clear, 16_392);
    drop(g);
    assert_eq!(prefix().deltas(), before);
}

#[test]
fn durable_cursor_preserves_primitive_gate_and_sparse_successor() {
    let high = u64::from(u32::MAX) + 100;
    let one = header(1, 2, high + 1);
    let source = Fixture::new(
        &[one],
        vec![
            row(one, 0, 1, Slot::integer(11)),
            row(one, high, 2, Slot::integer(22)),
        ],
    );
    let mut group = Group::new_cursor(source.clone(), EPOCH, &[one], inventory(2)).unwrap();
    assert_eq!(source.take_seeks(), []);
    assert_eq!(group.next(1, 0).unwrap().unwrap().order.ordinal, 0);
    assert_eq!(source.take_seeks(), [Seek::Lower(0)]);
    let key = Slot::integer(1);
    apply(&mut group, 1, Edit::Delete { key }, 32_777);
    assert_eq!(
        source.take_seeks(),
        [Seek::Point, Seek::Previous(0), Seek::Following(0)]
    );
    assert_eq!(group.next(1, 0).unwrap().unwrap().order.ordinal, high);
    assert_eq!(source.take_seeks(), [Seek::Lower(high)]);

    let reference = Slot::of(Kind::Reference, Payload::Reference(SlotIndex(42)));
    assert_eq!(
        group.edit(
            1,
            Edit::Set {
                key,
                value: reference
            },
            |_| { panic!("a reference must be rejected before admission") }
        ),
        Err::<_, Error<Infallible>>(Error::Refused(Refusal::Value))
    );
    assert!(source.take_seeks().is_empty());

    let source = Fixture::new(&[one], vec![row(one, high, 1, reference)]);
    source.live_reference.set(Some(SlotIndex(42)));
    let group = Group::new_cursor(source.clone(), EPOCH, &[one], inventory(2)).unwrap();
    assert_eq!(
        group.point(1, key),
        Err(Error::Source(SourceFault::Corrupt))
    );
    assert_eq!(group.next(1, 0), Err(Error::Source(SourceFault::Corrupt)));
    assert_eq!(source.take_seeks(), [Seek::Point, Seek::Lower(0)]);

    let two = header(2, 0, 0);
    assert!(matches!(
        Group::new_cursor(source, EPOCH, &[one, two], inventory(2)),
        Err(Error::Refused(Refusal::Header))
    ));
}

fn reference(index: u32) -> Slot {
    Slot::of(Kind::Reference, Payload::Reference(SlotIndex(index)))
}

fn object_key(index: u32) -> TrialMapKey {
    let mut key = [1; 9];
    key[1..].copy_from_slice(&u64::from(index).to_be_bytes());
    key
}

#[test]
fn reference_mode_preserves_identity_and_cursors() {
    let h = header(7, 2, 2);
    let key = reference(0);
    let shared = reference(42);
    let object_row = Row {
        key,
        canonical_key: object_key(0),
        ..row(h, 0, 0, shared)
    };
    let source = Fixture::new(&[h], vec![object_row, row(h, 1, 0, shared)]);
    source.live_key_reference.set(Some(SlotIndex(0)));
    source.live_reference.set(Some(SlotIndex(42)));
    let mut group = Group::new_reference(source.clone(), EPOCH, &[h], inventory(2)).unwrap();
    assert!(source.take_seeks().is_empty());
    assert_eq!(group.point(7, key).unwrap(), Some(object_row));
    assert_eq!(
        group.point(7, Slot::number(-0.0)).unwrap().unwrap().value,
        shared
    );
    let mut fresh = reference(43);
    assert_eq!(group.point(7, fresh).unwrap(), None);
    assert_eq!(source.take_seeks(), [Seek::Point; 3]);
    assert_eq!(source.reference_checks.get(), 3);

    fresh.next = SlotIndex(8);
    fresh.id = 12;
    fresh.flag = 1;
    assert_eq!(
        apply(
            &mut group,
            7,
            Edit::Set {
                key: fresh,
                value: fresh
            },
            49_201
        ),
        Effect::Inserted
    );
    let appended = group.point(7, fresh).unwrap().unwrap();
    assert_eq!(appended.key, reference(43));
    assert_eq!(appended.value, reference(43));
    assert_eq!(appended.order.ordinal, 2);
    assert_eq!(source.take_seeks(), [Seek::Point]);
    assert_eq!(group.next(7, 0).unwrap(), Some(object_row));
    apply(&mut group, 7, Edit::Delete { key }, 32_777);
    assert_eq!(group.next(7, 0).unwrap().unwrap().order.ordinal, 1);
    apply(&mut group, 7, Edit::Clear, 16_400);
    assert_eq!(group.next(7, 2).unwrap(), None);
    let mut nan = Slot::number(f64::NAN);
    nan.value = Payload::Number(f64::from_bits(0x7ff8_0000_0000_0010));
    for (key, canonical) in [(Slot::number(-0.0), 0.0), (nan, f64::NAN)] {
        let value = Slot::number(-0.0);
        assert_eq!(
            apply(&mut group, 7, Edit::Set { key, value }, 49_201),
            Effect::Inserted
        );
        let row = group.point(7, Slot::number(canonical)).unwrap().unwrap();
        assert_eq!(row.canonical_key, number_key(canonical));
        assert!(matches!(row.key.value, Payload::Number(n) if n.to_bits() == canonical.to_bits()));
        assert!(
            matches!(row.value.value, Payload::Number(n) if n.to_bits() == (-0.0_f64).to_bits())
        );
    }

    let second = header(8, 0, 0);
    assert!(matches!(
        Group::new_reference(source.clone(), EPOCH, &[h, second], inventory(2)),
        Err(Error::Refused(Refusal::Header))
    ));
    for old_group in [
        Group::new(source.clone(), EPOCH, &[h], inventory(2)),
        Group::new_cursor(source.clone(), EPOCH, &[h], inventory(2)),
        Group::new_point_only(source.clone(), EPOCH, &[h], inventory(2)),
    ] {
        assert_eq!(
            old_group.unwrap().point(7, key),
            Err(Error::Refused(Refusal::Key))
        );
    }
}

#[test]
fn reference_mode_rejects_invalid_selected_rows() {
    let h = header(7, 1, 1);
    let key = reference(0);
    let good = Row {
        key,
        canonical_key: object_key(0),
        ..row(h, 0, 0, reference(42))
    };
    for (live_key, live_value, fault) in [
        (None, Some(SlotIndex(42)), None),
        (Some(SlotIndex(0)), None, None),
        (
            Some(SlotIndex(0)),
            Some(SlotIndex(42)),
            Some(Fault::WrongKey),
        ),
        (
            Some(SlotIndex(0)),
            Some(SlotIndex(42)),
            Some(Fault::WrongScope),
        ),
        (
            Some(SlotIndex(0)),
            Some(SlotIndex(42)),
            Some(Fault::LinkedValue),
        ),
    ] {
        let source = Fixture::new(&[h], vec![good]);
        source.live_key_reference.set(live_key);
        source.live_reference.set(live_value);
        source.fault.set(fault);
        let mut group = Group::new_reference(source.clone(), EPOCH, &[h], inventory(1)).unwrap();
        assert_eq!(
            group.point(7, key),
            Err(Error::Source(SourceFault::Corrupt))
        );
        assert_eq!(group.next(7, 0), Err(Error::Source(SourceFault::Corrupt)));
        for edit in [
            Edit::Delete { key },
            Edit::Set {
                key,
                value: Slot::undefined(),
            },
        ] {
            assert_eq!(
                group.edit(7, edit, |_| -> Result<(), Infallible> {
                    panic!("invalid base row admitted")
                }),
                Err(Error::Source(SourceFault::Corrupt))
            );
        }
        assert_eq!(
            source.take_seeks(),
            [Seek::Point, Seek::Lower(0), Seek::Point, Seek::Point]
        );
        assert!(group.deltas().is_empty());
    }
    let source = Fixture::new(&[h], vec![good]);
    let mut group = Group::new_reference(source.clone(), EPOCH, &[h], inventory(1)).unwrap();
    let null = reference(SlotIndex::NULL.0);
    assert_eq!(group.point(7, null), Err(Error::Refused(Refusal::Key)));
    assert_eq!(
        group.edit(
            7,
            Edit::Set { key, value: null },
            |_| -> Result<(), Infallible> { panic!("null reference admitted") }
        ),
        Err(Error::Refused(Refusal::Value))
    );
    assert!(source.take_seeks().is_empty());
}
