//! Native execution, point shape, fuel and publication for template literals.

use pigiron::{
    program_wire::{
        compile_artifact_for_profile, install_for_profile, load_artifact, ScriptProfile,
    },
    store::{
        Change, MemoryStore, NextHead, Output, PointKey, Publication, Space, Store, StoreError,
        StoreErrorKind, StoreGroup,
    },
    vm::{create_template_literals_compartment, run_delivery, DeliveryProgress, Endowment},
};

const PROFILE: ScriptProfile = ScriptProfile::TemplateLiterals;
const BUDGET: u64 = 200_000;
const PREFIX: &[u8] = b"script-template-site/";

fn install(group: &mut impl StoreGroup, compartment: u64, source: &str) -> Vec<u8> {
    let artifact = compile_artifact_for_profile(source, PROFILE)
        .unwrap_or_else(|error| panic!("compile {source}: {error:?}"));
    install_for_profile(group, compartment, &artifact, PROFILE).unwrap();
    artifact.bytes().to_vec()
}

fn run(group: &mut impl StoreGroup, compartment: u64, source: &str) -> u64 {
    let result = run_delivery(group, compartment, source, BUDGET).unwrap();
    let DeliveryProgress::Quiescent { fuel } = result else {
        panic!("{result:?}");
    };
    assert_eq!(fuel.schedule, "pigiron-script-work-30");
    fuel.consumed
}

fn publish(group: impl StoreGroup, revision: &str) {
    let format_version = group.checkpoint_format().to_owned();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version,
                consumer: vec![],
            },
            &[]
        ),
        Publication::Committed(_)
    ));
}

#[test]
fn templates_observe_conversion_receivers_and_frozen_descriptors() {
    let source = r#"
        var log = '';
        var o = { [Symbol.toPrimitive](hint) { log += hint; return 'Z'; } };
        var s = `a${o}${(log += '!', -0)}b`;
        var early = false, wrong = false, n = 0;
        try { `${Symbol()}${++n}`; } catch (e) { early = e instanceof TypeError; }
        try { (0)`q${++n}`; } catch (e) { wrong = e instanceof TypeError; }
        var target = { get tag() {
            log += 'get';
            return function (parts, arg) {
                log += this === target && arg === o ? 'ok' : 'bad';
                return parts;
            };
        }};
        var t = (target.tag)`\x${(log += 'arg', o)}\uD800`;
        var raw = t.raw;
        var tag = parts => parts;
        if ((false?.5:tag)`x`[0] !== 'x' || (true?.5:tag) !== 0.5) throw new Error();
        var make = () => () => tag`x`;
        var a = make()(), b = make()(), c = tag`x`;
        var indices = Object.getOwnPropertyDescriptor(t, '0');
        var length = Object.getOwnPropertyDescriptor(t, 'length');
        var name = Object.getOwnPropertyDescriptor(t, 'raw');
        var write = false;
        try { t[0] = 3; } catch (e) { write = e instanceof TypeError; }
        emit(new Uint8Array([
            s === 'aZ0b', log === 'string!getargok', early && wrong && n === 1,
            t[0] === undefined && t[1] === '\uD800',
            raw[0] === '\\x' && raw[1] === '\\uD800',
            Array.isArray(t) && Array.isArray(raw) && t !== raw,
            Object.getPrototypeOf(t) === Array.prototype && Object.getPrototypeOf(raw) === Array.prototype,
            Object.isFrozen(t) && Object.isFrozen(raw) && write,
            Object.keys(t).join() === '0,1' && Object.keys(raw).join() === '0,1',
            Object.getOwnPropertyNames(raw).join() === '0,1,length',
            !indices.writable && indices.enumerable && !indices.configurable,
            !length.writable && !length.enumerable && !length.configurable && length.value === 2,
            !name.writable && !name.enumerable && !name.configurable && name.value === raw,
            a === b && a.raw === b.raw && a !== c && a.raw !== c.raw
        ]));
    "#;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_template_literals_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 16,
        }],
    )
    .unwrap();
    install(&mut group, 1, source);
    run(&mut group, 1, source);
    publish(group, "done");
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "done").unwrap().unwrap();
    assert_eq!(batch.len(), 1);
    assert_eq!(batch[0].payload, [1; 14]);
}

fn template_keys(artifact: &[u8]) -> Vec<PointKey> {
    let program = load_artifact(artifact).unwrap();
    let digest = program.identity().unwrap();
    program
        .ops()
        .iter()
        .enumerate()
        .filter_map(|(pc, _)| program.template_site_offset(0, pc))
        .map(|offset| PointKey {
            space: Space::Execution,
            key: [PREFIX, &digest, &[0; 4], &offset.to_be_bytes()].concat(),
        })
        .collect()
}

fn allocation_key() -> PointKey {
    PointKey {
        space: Space::Allocation,
        key: b"object".to_vec(),
    }
}

fn meter_fixture(source: &str) -> (MemoryStore, PointKey) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_template_literals_compartment(&mut group, 1, &[]).unwrap();
    let setup = "var saved; function tag(parts) { return parts; }";
    install(&mut group, 1, setup);
    let artifact = install(&mut group, 1, source);
    let keys = template_keys(&artifact);
    assert_eq!(keys.len(), 1);
    run(&mut group, 1, setup);
    publish(group, "ready");
    (store, keys.into_iter().next().unwrap())
}

#[test]
fn site_fuel_is_exact_and_failed_prefixes_roll_back() {
    for (source, difference) in [("saved = tag`x`;", 9), (r"saved = tag`\x`;", 8)] {
        let (control, site) = meter_fixture(source);
        let allocation = allocation_key();
        let mut group = control.begin(Some("ready")).unwrap();
        let before = group.read(&[allocation.clone(), site.clone()]).unwrap();
        let miss = run(&mut group, 1, source);
        let after = group.read(&[allocation.clone(), site.clone()]).unwrap();
        assert_eq!(after[1].as_ref().unwrap().len(), 8);
        publish(group, "filled");
        let mut group = control.begin(Some("filled")).unwrap();
        let hit = run(&mut group, 1, source);
        assert_eq!(miss - hit, difference, "{source}");
        let hit_records = group.read(&[allocation.clone(), site.clone()]).unwrap();
        assert_eq!(hit_records[1], after[1]);
        let counter = |records: &[Option<Vec<u8>>]| {
            u64::from_be_bytes(records[0].as_deref().unwrap().try_into().unwrap())
        };
        assert_eq!(
            counter(&after) - counter(&before),
            counter(&hit_records) - counter(&after) + 2
        );
        group.discard().unwrap();

        let (retry, _) = meter_fixture(source);
        let mut group = retry.begin(Some("ready")).unwrap();
        for budget in 0..miss {
            let result = run_delivery(&mut group, 1, source, budget).unwrap();
            assert!(
                matches!(result, DeliveryProgress::FuelExhausted { .. }),
                "{budget}: {result:?}"
            );
            assert_eq!(
                group.read(&[allocation.clone(), site.clone()]).unwrap(),
                before
            );
        }
        let progress = run_delivery(&mut group, 1, source, miss).unwrap();
        assert!(matches!(progress, DeliveryProgress::Quiescent { fuel } if fuel.remaining == 0));
        assert_eq!(group.read(&[allocation, site]).unwrap(), after);
        publish(group, "filled");
        assert_eq!(retry.snapshot().unwrap(), control.snapshot().unwrap());
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SiteStep {
    Lookup,
    Allocate,
    Descriptor,
    Freeze,
    Stage,
}

struct FaultAt<G> {
    group: G,
    fail_at: usize,
    steps: Vec<SiteStep>,
}

impl<G> FaultAt<G> {
    fn step(&mut self, step: SiteStep) -> Result<(), StoreError> {
        self.steps.push(step);
        if self.steps.len() == self.fail_at {
            return Err(StoreError {
                kind: StoreErrorKind::Storage,
                diagnostic: "injected template failure".into(),
            });
        }
        Ok(())
    }
}

impl<G: StoreGroup> StoreGroup for FaultAt<G> {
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
        if !self.steps.is_empty() && self.steps.last() != Some(&SiteStep::Stage) {
            for change in changes {
                let Change::Put(point, _) = change else {
                    continue;
                };
                let step = match (point.space, point.key.as_slice()) {
                    (Space::Allocation, b"object") => SiteStep::Allocate,
                    (Space::Heap, [2, ..]) => SiteStep::Descriptor,
                    (Space::Heap, [13, ..]) => SiteStep::Freeze,
                    (Space::Execution, key) if key.starts_with(PREFIX) => SiteStep::Stage,
                    _ => continue,
                };
                self.step(step)?;
                break;
            }
        }
        self.group.stage(changes, outputs)
    }
    fn read(&mut self, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
        self.group.read(keys)
    }
    fn read_bounded(
        &mut self,
        key: &PointKey,
        limit: usize,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        if key.space == Space::Execution && key.key.starts_with(PREFIX) {
            assert_eq!(limit, 8);
            self.step(SiteStep::Lookup)?;
        }
        self.group.read_bounded(key, limit)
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

#[test]
fn storage_faults_leave_the_committed_image_unchanged_at_each_site_step() {
    let source = "saved = tag`x`;";
    let steps = [
        SiteStep::Lookup,
        SiteStep::Allocate,
        SiteStep::Allocate,
        SiteStep::Descriptor,
        SiteStep::Descriptor,
        SiteStep::Freeze,
        SiteStep::Descriptor,
        SiteStep::Freeze,
        SiteStep::Stage,
    ];
    let (control, site) = meter_fixture(source);
    let keys = [allocation_key(), site];
    let mut complete = FaultAt {
        group: control.begin(Some("ready")).unwrap(),
        fail_at: 0,
        steps: vec![],
    };
    run(&mut complete, 1, source);
    assert_eq!(complete.steps, steps);
    let expected = complete.read(&keys).unwrap();
    publish(complete, "done");

    let (store, _) = meter_fixture(source);
    let head = store.snapshot().unwrap();
    let before = store.begin(Some("ready")).unwrap().read(&keys).unwrap();
    for index in 1..=steps.len() {
        let mut group = FaultAt {
            group: store.begin(Some("ready")).unwrap(),
            fail_at: index,
            steps: vec![],
        };
        assert!(matches!(
            run_delivery(&mut group, 1, source, BUDGET),
            Err(error) if error.kind == StoreErrorKind::Storage
        ));
        assert_eq!(group.steps, steps[..index]);
        group.discard().unwrap();
        assert_eq!(store.snapshot().unwrap(), head);
        let mut reopened = store.begin(Some("ready")).unwrap();
        assert_eq!(reopened.read(&keys).unwrap(), before);
        reopened.discard().unwrap();
    }
    let mut reopened = store.begin(Some("ready")).unwrap();
    run(&mut reopened, 1, source);
    assert_eq!(reopened.read(&keys).unwrap(), expected);
    publish(reopened, "done");
}

#[test]
fn cache_hit_validates_only_the_cooked_reference() {
    let source = "saved = tag`x`;";
    for invalid in [
        vec![0; 7],
        vec![0; 8],
        vec![1; 9],
        1u64.to_be_bytes().to_vec(),
    ] {
        let (store, site) = meter_fixture(source);
        let mut group = store.begin(Some("ready")).unwrap();
        group.stage_group(&[Change::Put(site, invalid)]).unwrap();
        assert!(matches!(
            run_delivery(&mut group, 1, source, BUDGET),
            Err(error) if error.kind == StoreErrorKind::Corrupt
        ));
        group.discard().unwrap();
    }
}

#[test]
fn a_caught_abrupt_completion_keeps_the_already_staged_site() {
    let source = r#"
        var caught = false;
        var token = {};
        var retained;
        var seen;
        function tag(parts, value) { retained = parts; return value; }
        function f(callback) { return tag`x${callback()}`; }
        function reenter() {
            f(() => 0);
            seen = retained;
            throw token;
        }
        try { f(reenter); } catch (e) { caught = e === token; }
        f(() => 3);
        emit(new Uint8Array([caught && seen === retained && seen.raw === retained.raw]));
    "#;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_template_literals_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 16,
        }],
    )
    .unwrap();
    install(&mut group, 1, source);
    run(&mut group, 1, source);
    publish(group, "caught");
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "caught").unwrap().unwrap();
    assert_eq!(batch[0].payload, [1]);
}

#[cfg(feature = "browser-cli")]
#[test]
fn explicit_transfer_rejects_malformed_keys_arrays_and_hidden_records() {
    use pigiron::store::transfer::LogicalCheckpoint;
    use serde_json::{json, Value};

    let source = "saved = tag`x`; saved = tag`x`;";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_template_literals_compartment(&mut group, 1, &[]).unwrap();
    let setup = "var saved; function tag(parts) { return parts; }";
    install(&mut group, 1, setup);
    install(&mut group, 1, source);
    run(&mut group, 1, setup);
    run(&mut group, 1, source);
    publish(group, "cached");

    let image = store.export_checkpoint("templates").unwrap().to_json();
    assert_eq!(
        LogicalCheckpoint::from_json(&image, "templates")
            .unwrap()
            .to_json(),
        image
    );
    let rows = image["points"].as_array().unwrap();
    let bytes = |value: &Value| serde_json::from_value::<Vec<u8>>(value.clone()).unwrap();
    let sites: Vec<_> = rows
        .iter()
        .enumerate()
        .filter(|(_, row)| bytes(&row[0][1]).starts_with(PREFIX))
        .map(|(index, _)| index)
        .collect();
    assert_eq!(sites.len(), 2);
    let first = sites[0];
    let second = sites[1];
    let cooked = bytes(&rows[first][1]);
    let mut raw_key = [&[2][..], &cooked].concat();
    raw_key.extend("raw".encode_utf16().flat_map(u16::to_be_bytes));
    let raw_row = rows
        .iter()
        .position(|row| bytes(&row[0][1]) == raw_key)
        .unwrap();
    let raw_record = bytes(&rows[raw_row][1]);
    let raw = &raw_record[3..];
    let raw_length_key = [&[13][..], raw].concat();
    let raw_length = rows
        .iter()
        .position(|row| bytes(&row[0][1]) == raw_length_key)
        .unwrap();
    let reject = |image: &Value| {
        assert!(matches!(
            LogicalCheckpoint::from_json(image, "templates"),
            Err(error) if error.kind == StoreErrorKind::Corrupt
        ));
    };
    let mut invalid = image.clone();
    invalid["points"][first][0][0] = json!(0);
    reject(&invalid);
    let mut invalid = image.clone();
    invalid["points"][first][0][1].as_array_mut().unwrap().pop();
    reject(&invalid);
    let mut invalid = image.clone();
    invalid["points"][first][1] = json!(vec![0u8; 8]);
    reject(&invalid);
    let mut invalid = image.clone();
    invalid["points"][first][0][1][60] = json!(255);
    reject(&invalid);
    let mut invalid = image.clone();
    invalid["points"][first][0][1][21] = json!(255);
    reject(&invalid);
    let mut invalid = image.clone();
    invalid["points"][first][1] = rows[second][1].clone();
    reject(&invalid);
    let mut invalid = image.clone();
    invalid["points"][raw_row][1] = json!([&raw_record[..3], &cooked].concat());
    reject(&invalid);
    let mut invalid = image.clone();
    invalid["points"][raw_row][1][1] = json!(2);
    reject(&invalid);
    let mut invalid = image.clone();
    invalid["points"][raw_length][1] = json!([0]);
    reject(&invalid);
    let mut invalid = image.clone();
    invalid["points"]
        .as_array_mut()
        .unwrap()
        .push(json!([[1, ([&[2][..], raw, &[0, b'z']].concat())], [0]]));
    reject(&invalid);
    let key = PointKey {
        space: Space::Execution,
        key: bytes(&rows[first][0][1]),
    };
    let mut corrupt = store.begin(Some("cached")).unwrap();
    corrupt
        .stage_group(&[Change::Put(key, vec![0; 8])])
        .unwrap();
    publish(corrupt, "corrupt");
    assert!(matches!(
        store.export_checkpoint("templates"),
        Err(error) if error.kind == StoreErrorKind::Corrupt
    ));
}

#[test]
fn concat_debits_after_conversion_and_bounds_the_final_assembly() {
    const SETUP: &str = "var saved, part = 'xx';";
    const BASE: &str = "saved = part;";
    const CONCAT: &str = "saved = `a${part}b`;";
    const OVERSIZED: &str = "
        part = 'x';
        for (var i = 0; i < 15; ++i) part = part + part;
        saved = `a${part}${part}`;
    ";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_template_literals_compartment(&mut group, 1, &[]).unwrap();
    for source in [SETUP, BASE, CONCAT, OVERSIZED] {
        install(&mut group, 1, source);
    }
    run(&mut group, 1, SETUP);
    let base = run(&mut group, 1, BASE);
    let concat = run(&mut group, 1, CONCAT);
    // Four dispatches, two literal loads, one String conversion and five assembly credits.
    assert_eq!(concat - base, 4 + 2 + 1 + 5);
    assert!(matches!(
        run_delivery(&mut group, 1, CONCAT, concat - 1).unwrap(),
        DeliveryProgress::FuelExhausted { .. }
    ));
    assert!(matches!(
        run_delivery(&mut group, 1, CONCAT, concat).unwrap(),
        DeliveryProgress::Quiescent { fuel } if fuel.remaining == 0
    ));
    assert!(matches!(
        run_delivery(&mut group, 1, OVERSIZED, BUDGET).unwrap(),
        DeliveryProgress::ResourceExhausted {
            resource: "string-code-units",
            ..
        }
    ));
    // The failed delivery attempted to replace `part`; its original assembly work is unchanged.
    assert_eq!(run(&mut group, 1, CONCAT), concat);
}

#[cfg(feature = "browser-cli")]
#[test]
fn transfer_and_ordinary_resume_require_retained_string_operands() {
    use pigiron::{
        heap::{encode_value, Value},
        store::transfer::LogicalCheckpoint,
    };
    use serde_json::json;

    let source = r#"
        var resolve;
        var gate = new Promise(ok => { resolve = ok; });
        var outcome;
        async function task() { outcome = `left${await gate}right`; }
        task();
    "#;
    let resume = "resolve(1);";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_template_literals_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, 1, source);
    install(&mut group, 1, resume);
    run(&mut group, 1, source);
    publish(group, "suspended");

    let expected = encode_value(&Value::from("left"));
    let mut image = store.export_checkpoint("templates").unwrap().to_json();
    let row = image["points"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| {
            let key: Vec<u8> = serde_json::from_value(row[0][1].clone()).unwrap();
            key.starts_with(b"script-async-value/") && row[1] == json!(expected)
        })
        .expect("retained leading String");
    let key = PointKey {
        space: Space::Execution,
        key: serde_json::from_value(row[0][1].clone()).unwrap(),
    };
    let invalid = encode_value(&Value::Undefined);
    row[1] = json!(invalid);
    assert!(matches!(
        LogicalCheckpoint::from_json(&image, "templates"),
        Err(error) if error.kind == StoreErrorKind::Corrupt
    ));
    let mut group = store.begin(Some("suspended")).unwrap();
    group.stage_group(&[Change::Put(key, invalid)]).unwrap();
    assert!(matches!(
        run_delivery(&mut group, 1, resume, BUDGET),
        Err(error) if error.kind == StoreErrorKind::Corrupt
    ));
    group.discard().unwrap();
    let mut group = store.begin(Some("suspended")).unwrap();
    run(&mut group, 1, resume);
}
