//! Native fuel cutoffs for a verifier-selected saved private class owner.

use pigiron::{
    heap::{Heap, ObjectId, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{
        Change, MemoryStore, NextHead, Output, PointKey, Publication, Space, Store, StoreError,
        StoreErrorKind, StoreGroup, PRIVATE_CLASS_ELEMENTS_FORMAT,
    },
    vm::{
        compartment_global, create_private_class_elements_compartment, run_delivery,
        DeliveryProgress,
    },
};

const BUDGET: u64 = 1_000_000;
const PROFILE: ScriptProfile = ScriptProfile::PrivateClassElements;
const ASYNC: &str = r#"
    let probe;
    const gate = new Promise(() => {});
    var owner = async () => {
        return class {
            #m() {}
            [(probe = o => #m in o, await gate)] = 0;
        };
    };
    owner();
"#;
const GENERATOR: &str = r#"
    let probe;
    function* owner() {
        return class {
            #m() {}
            [(probe = o => #m in o, yield 1)] = 0;
        };
    }
    const pending = owner();
    pending.next();
"#;
const GENERATOR_METHOD: &str = r#"
    let probe;
    class Outer {
        *generate() {
            return class {
                #m() {}
                [(probe = o => #m in o, yield 1)] = 0;
            };
        }
    }
    const factory = new Outer();
    var owner = factory.generate;
    const pending = owner.call(factory);
    pending.next();
"#;
const PROBE: &str = "if (probe({}) !== false) throw 8;";
const RESUME: &str = "pending.next('key');";

fn heap_key(id: ObjectId, tag: u8) -> PointKey {
    PointKey {
        space: Space::Heap,
        key: [&[tag][..], &id.to_bytes()].concat(),
    }
}

fn execution_key(id: ObjectId, prefix: &[u8]) -> PointKey {
    PointKey {
        space: Space::Execution,
        key: [prefix, &id.to_bytes()].concat(),
    }
}

struct Traced<'a, G> {
    group: G,
    selected: &'a [PointKey],
    reads: Vec<(usize, usize)>,
}

impl<G: StoreGroup> StoreGroup for Traced<'_, G> {
    fn checkpoint_format(&self) -> &str {
        self.group.checkpoint_format()
    }

    fn fail_group(&mut self) {
        self.group.fail_group();
    }

    fn stage_group(&mut self, changes: &[Change]) -> Result<(), StoreError> {
        self.group.stage_group(changes)
    }

    fn begin_delivery(&mut self) -> Result<(), StoreError> {
        self.group.begin_delivery()
    }

    fn stage(&mut self, changes: &[Change], outputs: &[Output]) -> Result<(), StoreError> {
        self.group.stage(changes, outputs)
    }

    fn read(&mut self, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
        assert!(keys.iter().all(|key| !self.selected.contains(key)));
        self.group.read(keys)
    }

    fn read_bounded(
        &mut self,
        key: &PointKey,
        max_bytes: usize,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        if let Some(index) = self.selected.iter().position(|point| point == key) {
            self.reads.push((index, max_bytes));
        }
        self.group.read_bounded(key, max_bytes)
    }

    fn read_artifact_len(
        &mut self,
        key: &PointKey,
        max_bytes: usize,
    ) -> Result<Option<usize>, StoreError> {
        self.group.read_artifact_len(key, max_bytes)
    }

    fn finish_delivery(&mut self) -> Result<(), StoreError> {
        self.group.finish_delivery()
    }

    fn discard_delivery(&mut self) -> Result<(), StoreError> {
        self.group.discard_delivery()
    }

    fn discard(self) -> Result<(), StoreError> {
        self.group.discard()
    }

    fn commit(self, next: NextHead, retire: &[String]) -> Publication {
        self.group.commit(next, retire)
    }
}

fn seed(source: &str) -> (MemoryStore, ObjectId) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_private_class_elements_compartment(&mut group, 1, &[]).unwrap();
    for script in [source, PROBE, RESUME] {
        let artifact = compile_artifact_for_profile(script, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    assert!(matches!(
        run_delivery(&mut group, 1, source, BUDGET).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    let global = compartment_global(&mut group, 1).unwrap().unwrap();
    let owner_name = "owner".encode_utf16().collect::<Vec<_>>();
    let Value::Object(owner) = Heap::new(&mut group)
        .get_property(global, &owner_name)
        .unwrap()
    else {
        panic!("the suspended owner is not a Script Function");
    };
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "parked".into(),
                format_version: PRIVATE_CLASS_ELEMENTS_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[],
        ),
        Publication::Committed(_)
    ));
    (store, owner)
}

fn probe(
    store: &MemoryStore,
    keys: &[PointKey],
    budget: u64,
    mutate: Option<(usize, &[u8])>,
    source: &str,
) -> (Result<DeliveryProgress, StoreError>, Vec<(usize, usize)>) {
    let mut group = store.begin(Some("parked")).unwrap();
    if let Some((index, bytes)) = mutate {
        group
            .stage_group(&[Change::Put(keys[index].clone(), bytes.to_vec())])
            .unwrap();
    }
    let mut trace = Traced {
        group,
        selected: keys,
        reads: Vec::new(),
    };
    let result = run_delivery(&mut trace, 1, source, budget);
    let reads = std::mem::take(&mut trace.reads);
    trace.discard().unwrap();
    (result, reads)
}

fn first_read_fuel(store: &MemoryStore, keys: &[PointKey], index: usize, cap: u64) -> u64 {
    let mut low = 0;
    let mut high = cap;
    while low < high {
        let mid = low + (high - low) / 2;
        let (result, reads) = probe(store, keys, mid, None, PROBE);
        assert!(result.is_ok(), "{result:?}");
        if reads.iter().any(|&(read, _)| read == index) {
            high = mid;
        } else {
            low = mid + 1;
        }
    }
    low
}

fn check_saved_callee(source: &str, generator: bool) {
    let (store, owner) = seed(source);
    let head = store.snapshot().unwrap();
    // Independent physical keys for each selected read and the irrelevant
    // prototype record. The last two keys are the arrow receiver and prototype.
    let keys = [
        execution_key(owner, b"script-closure/"),
        heap_key(owner, 1),
        heap_key(owner, 15),
        execution_key(owner, b"script-resolver/"),
        execution_key(owner, b"script-promise-executor/"),
        execution_key(owner, b"script-promise-all-element/"),
        execution_key(owner, b"script-arrow-this/"),
        heap_key(owner, 7),
    ];
    let (result, reads) = probe(&store, &keys, BUDGET, None, PROBE);
    let DeliveryProgress::Quiescent { fuel } = result.unwrap() else {
        panic!("valid saved private owner did not complete");
    };
    let count = if generator { 7 } else { 6 };
    let expected_indices = (0..count).collect::<Vec<_>>();
    assert!(!reads.is_empty());
    for group in reads.chunks(count) {
        assert_eq!(
            group.iter().map(|&(index, _)| index).collect::<Vec<_>>(),
            expected_indices
        );
        assert!(
            group[0].1 > 8,
            "closure read is bounded by its header and captures"
        );
        assert_eq!(group[1].1, 25, "one exact Heap function record");
        assert!(group[2..].iter().all(|&(_, width)| width == 0));
    }

    let mut previous = first_read_fuel(&store, &keys, 0, fuel.consumed);
    for index in 1..count {
        let cutoff = first_read_fuel(&store, &keys, index, fuel.consumed);
        assert_eq!(cutoff, previous + 1, "authority point {index}");
        previous = cutoff;
        let forged: &[u8] = if index == 1 { &[0x0e] } else { &[1, 2, 3] };
        let (result, reads) = probe(&store, &keys, cutoff - 1, Some((index, forged)), PROBE);
        assert!(matches!(
            result.unwrap(),
            DeliveryProgress::FuelExhausted { .. }
        ));
        assert!(!reads.iter().any(|&(read, _)| read == index));

        let (result, reads) = probe(&store, &keys, cutoff, Some((index, forged)), PROBE);
        assert_eq!(result.unwrap_err().kind, StoreErrorKind::Corrupt);
        assert_eq!(reads.last().map(|&(read, _)| read), Some(index));
    }

    if generator {
        // Selected authentication does not inspect the current callable prototype.
        // Actual resume still uses the inherited dispatch checks.
        let change = Some((7, &[0xff][..]));
        let (result, reads) = probe(&store, &keys, fuel.consumed, change, PROBE);
        assert!(matches!(
            result.unwrap(),
            DeliveryProgress::Quiescent { .. }
        ));
        assert!(reads.iter().all(|&(read, _)| read != 7));
        let (result, _) = probe(&store, &keys, BUDGET, change, RESUME);
        assert_eq!(result.unwrap_err().kind, StoreErrorKind::Corrupt);
    }
    assert_eq!(store.snapshot().unwrap(), head);
}

#[test]
fn saved_async_builder_authenticates_and_meters_the_selected_arrow_callee() {
    check_saved_callee(ASYNC, false);
}

#[test]
fn saved_generator_builder_authenticates_the_callee_without_dispatch_metadata() {
    check_saved_callee(GENERATOR, true);
}

#[test]
fn saved_generator_builder_accepts_the_verified_method_callee_kind() {
    check_saved_callee(GENERATOR_METHOD, true);
}
