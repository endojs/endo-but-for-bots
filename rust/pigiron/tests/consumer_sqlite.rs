#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{
    env, fs,
    num::NonZeroU128,
    path::Path,
    process::{self, Command},
};

use pigiron::{
    heap::{Heap, ObjectKind, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::{SqliteStore, SqliteWork},
    store::{
        Change, Head, NextHead, OutboundRecord, Output, PointKey, Publication, Reconciliation,
        Space, StoreError, StoreErrorKind, StoreGroup, BITWISE_CONSUMER_MESSAGE_DELIVERY_FORMAT,
        CONSUMER_MESSAGE_DELIVERY_FORMAT,
    },
    vm::{
        admit_guest_compartment, compartment_global, create_bitwise_compartment,
        create_exponentiation_compartment, initialize_consumer, initialize_consumer_for_profile,
        open_consumer, recover_resolver, release_resolver, retain_resolver, run_delivery,
        run_resolver_delivery, DeliveryProgress, Endowment, Lineage, Origin, PinEntropy, PinToken,
        Scalar, BITWISE_CONSUMER_INVOKE_SCHEDULE, CONSUMER_INVOKE_SCHEDULE,
    },
};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;
use cold::Fixture;

const LINEAGE: Lineage = Lineage::new([0x19; 32]);
const ORIGIN: Origin = Origin::new(LINEAGE, 1);
const PROFILE: ScriptProfile = ScriptProfile::Exponentiation;
const FORMAT: &str = CONSUMER_MESSAGE_DELIVERY_FORMAT;
const TAG: u32 = 37;
const BUDGET: u64 = 20_000;
const REPLY: Scalar<'static> = Scalar::NumberBits(42.0f64.to_bits());
const CHILD: &str = "
    globalThis.marker = 67;
    {
    let resolveReply, rejectReply;
    let pending = new Promise(function (resolve, reject) {
        resolveReply = resolve;
        rejectReply = reject;
    });
    (async function () {
        try {
            var value = await pending;
            out(new Uint8Array([value]));
            out(new Uint8Array([globalThis.marker]));
        } catch (reason) {
            out(new Uint8Array([reason]));
            out(new Uint8Array([globalThis.marker + 1]));
        }
    })();
    let exported = { resolve: resolveReply, reject: rejectReply };
    resolveReply = rejectReply = pending = undefined;
    exported;
    }
";
const CREATE: &str = "
    globalThis.marker = 199;
    var child = new Compartment({ out: out });
    globalThis.unrelated = new Map();
";
const CLEAR_AND_ISSUE: &str = "
    globalThis.reply = undefined;
    globalThis.rejectReply = undefined;
    globalThis.boundReply = undefined;
    lexicalOnly = undefined;
    out(new Uint8Array([17]));
";
const PREFIX: &str = "out(new Uint8Array([23]));";

fn install(group: &mut impl StoreGroup, source: &str) {
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(group, 1, &artifact, PROFILE).unwrap();
}

fn run(group: &mut impl StoreGroup, source: &str) {
    assert!(matches!(
        run_delivery(group, 1, source, BUDGET).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
}

fn setup(store: &SqliteStore, count: u32) {
    let mut group = store.begin(None).unwrap();
    initialize_consumer(&mut group, LINEAGE).unwrap();
    create_exponentiation_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: TAG,
        }],
    )
    .unwrap();
    let expose = format!(
        "
        let lexicalOnly;
        {{
        const pair = child.evaluate({CHILD:?});
        lexicalOnly = pair.resolve;
        globalThis.reply = pair.resolve;
        globalThis.rejectReply = pair.reject;
        globalThis.ordinary = function () {{}};
        globalThis.boundReply = pair.resolve.bind(undefined);
        }}
        Object.defineProperty(globalThis, 'accessor', {{
            get: function () {{ out(new Uint8Array([99])); return globalThis.reply; }}
        }});
    "
    );
    for source in [CREATE, &expose, CLEAR_AND_ISSUE, PREFIX] {
        install(&mut group, source);
    }
    run(&mut group, CREATE);
    let artifact = compile_artifact_for_profile(CHILD, PROFILE).unwrap();
    admit_guest_compartment(&mut group, 1, "child", &artifact).unwrap();
    run(&mut group, &expose);
    for name in [
        "lexicalOnly",
        "ordinary",
        "boundReply",
        "accessor",
        "absent",
    ] {
        assert!(
            retain_resolver(
                &mut group,
                ORIGIN,
                &units(name),
                PinEntropy::new([0xff; 16]),
                "intent"
            )
            .unwrap()
            .is_none(),
            "{name}"
        );
    }
    let receipts = ["reply", "reply", "rejectReply"]
        .into_iter()
        .enumerate()
        .map(|(index, name)| {
            let receipt = retain_resolver(
                &mut group,
                ORIGIN,
                &units(name),
                PinEntropy::new([index as u8 + 1; 16]),
                "intent",
            )
            .unwrap()
            .unwrap();
            assert_eq!(receipt.serial().get(), index as u128 + 1);
            receipt
        })
        .collect::<Vec<_>>();
    run(&mut group, CLEAR_AND_ISSUE);
    let global = compartment_global(&mut group, 1).unwrap().unwrap();
    let mut heap = Heap::for_initialization(&mut group);
    let Value::Object(map) = heap.get_property(global, &units("unrelated")).unwrap() else {
        panic!("missing reachable Map");
    };
    for index in 0..count {
        let object = heap.allocate(ObjectKind::Ordinary).unwrap();
        heap.map_set(
            map,
            &Value::Number(f64::from(index)),
            &Value::Object(object),
        )
        .unwrap();
    }
    assert_eq!(heap.map_size(map).unwrap(), u64::from(count));
    assert_eq!(store.snapshot().unwrap(), None);
    let consumer = receipts
        .iter()
        .flat_map(|receipt| receipt.serial().get().to_be_bytes())
        .collect();
    assert!(matches!(
        group.commit(next("intent", consumer), &[]),
        Publication::Committed(_)
    ));
}

fn units(name: &str) -> Vec<u16> {
    name.encode_utf16().collect()
}

fn next(revision: &str, consumer: Vec<u8>) -> NextHead {
    NextHead {
        revision: revision.into(),
        format_version: FORMAT.into(),
        consumer,
    }
}

fn recovered(store: &SqliteStore, head: &Head, index: usize) -> PinToken {
    let serial = u128::from_be_bytes(
        head.consumer[index * 16..(index + 1) * 16]
            .try_into()
            .unwrap(),
    );
    recover_resolver(store, head, ORIGIN, NonZeroU128::new(serial).unwrap())
        .unwrap()
        .unwrap()
}

fn assert_batch(store: &SqliteStore, head: &Head, revision: &str, bytes: &[u8]) {
    assert_eq!(
        store.batch(head, revision).unwrap().unwrap(),
        bytes
            .iter()
            .enumerate()
            .map(|(ordinal, byte)| OutboundRecord {
                revision: revision.into(),
                ordinal: ordinal as u64,
                tag: TAG,
                payload: vec![*byte]
            })
            .collect::<Vec<_>>()
    );
}

struct Observed<G> {
    group: G,
    staged: Vec<Output>,
    code_lengths: Vec<(PointKey, Option<usize>)>,
    code_reads: Vec<(PointKey, Option<usize>)>,
}

impl<G: StoreGroup> StoreGroup for Observed<G> {
    fn supports_consumer_message_delivery(&self) -> bool {
        self.group.supports_consumer_message_delivery()
    }
    fn checkpoint_format(&self) -> &str {
        self.group.checkpoint_format()
    }
    fn consumer_lineage(&self) -> Option<[u8; 32]> {
        self.group.consumer_lineage()
    }
    fn fail_group(&mut self) {
        self.group.fail_group();
    }
    fn stage_group(&mut self, changes: &[Change]) -> Result<(), StoreError> {
        self.group.stage_group(changes)
    }
    fn begin_delivery(&mut self) -> Result<(), StoreError> {
        self.staged.clear();
        self.code_lengths.clear();
        self.code_reads.clear();
        self.group.begin_delivery()
    }
    fn stage(&mut self, changes: &[Change], outputs: &[Output]) -> Result<(), StoreError> {
        self.group.stage(changes, outputs)?;
        self.staged.extend_from_slice(outputs);
        Ok(())
    }
    fn read(&mut self, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
        let values = self.group.read(keys)?;
        self.code_reads.extend(
            keys.iter()
                .zip(&values)
                .filter(|(key, _)| key.space == Space::Code)
                .map(|(key, value)| (key.clone(), value.as_ref().map(Vec::len))),
        );
        Ok(values)
    }
    fn read_bounded(
        &mut self,
        key: &PointKey,
        width: usize,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        let value = self.group.read_bounded(key, width)?;
        if key.space == Space::Code {
            self.code_reads
                .push((key.clone(), value.as_ref().map(Vec::len)));
        }
        Ok(value)
    }
    fn read_artifact_len(
        &mut self,
        key: &PointKey,
        width: usize,
    ) -> Result<Option<usize>, StoreError> {
        let length = self.group.read_artifact_len(key, width)?;
        self.code_lengths.push((key.clone(), length));
        Ok(length)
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

fn delivery_child(path: &Path, mode: &str) {
    let store = SqliteStore::open(path).unwrap();
    assert!(matches!(
        store.reconcile(None, "intent", true),
        Reconciliation::Committed(_)
    ));
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!((&*head.revision, &*head.frontier), ("intent", "3"));
    assert_batch(&store, &head, "intent", &[17]);
    let reject = mode == "reject";
    let (token, alias) = if mode == "scale" {
        // The embedding already recovered and stored these handles. The newly
        // opened process reaches the selected heap graph during the invocation.
        let tokens = fs::read(path.with_extension("tokens")).unwrap();
        (
            PinToken::from_bytes(tokens[..64].try_into().unwrap()).unwrap(),
            PinToken::from_bytes(tokens[64..].try_into().unwrap()).unwrap(),
        )
    } else {
        (
            recovered(&store, &head, if reject { 2 } else { 0 }),
            recovered(&store, &head, 1),
        )
    };
    assert!(token != alias);

    let mut group = Observed {
        group: open_consumer(&store, &head, LINEAGE).unwrap(),
        staged: Vec::new(),
        code_lengths: Vec::new(),
        code_reads: Vec::new(),
    };
    if mode != "scale" {
        assert_eq!(
            run_resolver_delivery(&mut group, Origin::new(LINEAGE, 2), &token, REPLY, BUDGET)
                .unwrap(),
            DeliveryProgress::Rejected
        );
    }
    run(&mut group, PREFIX);
    let after_prefix = store.work();
    let to_fuel = |result| {
        let DeliveryProgress::Quiescent { fuel } = result else {
            panic!("reply failed: {result:?}");
        };
        assert_eq!(fuel.schedule, CONSUMER_INVOKE_SCHEDULE);
        fuel.consumed
    };
    if matches!(mode, "control" | "reject" | "scale") {
        let cost =
            to_fuel(run_resolver_delivery(&mut group, ORIGIN, &token, REPLY, BUDGET).unwrap());
        let after_reply = store.work();
        let delta = SqliteWork {
            read_records: after_reply.read_records - after_prefix.read_records,
            read_bytes: after_reply.read_bytes - after_prefix.read_bytes,
            written_records: after_reply.written_records - after_prefix.written_records,
            written_bytes: after_reply.written_bytes - after_prefix.written_bytes,
            vm_steps: after_reply.vm_steps - after_prefix.vm_steps,
            fullscan_steps: after_reply.fullscan_steps - after_prefix.fullscan_steps,
        };
        assert!(delta.read_records <= 200, "{delta:?}");
        assert!(delta.read_bytes <= 16 * 1024, "{delta:?}");
        assert_eq!(delta.fullscan_steps, 0, "{delta:?}");
        println!("REPLY {cost} {delta:?}");
    } else {
        let exact: u64 = env::var("PIGIRON_RESOLVER_PARAMETER")
            .unwrap()
            .parse()
            .unwrap();
        assert!(matches!(
            run_resolver_delivery(&mut group, ORIGIN, &token, REPLY, exact - 1).unwrap(),
            DeliveryProgress::FuelExhausted { .. }
        ));
        let short_outputs = group.staged.len();
        let mut cutoff = exact - 1;
        while group.staged.len() > 1 {
            cutoff -= 1;
            assert!(matches!(
                run_resolver_delivery(&mut group, ORIGIN, &token, REPLY, cutoff).unwrap(),
                DeliveryProgress::FuelExhausted { .. }
            ));
        }
        assert_eq!(
            group.staged,
            [Output {
                tag: TAG,
                payload: vec![42]
            }]
        );
        assert_eq!(store.snapshot().unwrap().unwrap(), head);
        assert_eq!(
            to_fuel(run_resolver_delivery(&mut group, ORIGIN, &token, REPLY, exact).unwrap()),
            exact
        );
        println!("ROLLBACK exact={exact} short_outputs={short_outputs} one_staged_output_cutoff={cutoff}");
    }
    assert_eq!(group.code_lengths, group.code_reads);
    let [(key, Some(bytes))] = group.code_reads.as_slice() else {
        panic!(
            "expected one bounded continuation artifact load: {:?}",
            group.code_reads
        );
    };
    assert_eq!(key.key.len(), 32);
    assert!(*bytes > 0);
    println!("ARTIFACT {bytes} bytes");

    let no_op = to_fuel(run_resolver_delivery(&mut group, ORIGIN, &alias, REPLY, BUDGET).unwrap());
    assert!(group.staged.is_empty());
    assert!(group.code_lengths.is_empty() && group.code_reads.is_empty());
    assert_eq!(no_op, 9);
    println!("CLAIMED {no_op}");

    if mode == "crash" {
        process::exit(17);
    }
    assert!(matches!(
        group.commit(next("reply", head.consumer.clone()), &[]),
        Publication::Committed(_)
    ));
    // Exit with no acknowledgement to the embedding, even though SQLite committed.
    if mode == "retry" {
        process::exit(18);
    }
}

fn child(path: &Path, mode: &str, parameter: Option<&str>) -> String {
    let output = Command::new(env::current_exe().unwrap())
        .args(["--exact", "cold_child", "--ignored", "--nocapture"])
        .env("PIGIRON_RESOLVER_SQLITE", path)
        .env("PIGIRON_RESOLVER_MODE", mode)
        .env("PIGIRON_RESOLVER_PARAMETER", parameter.unwrap_or(""))
        .output()
        .unwrap();
    let expected = match mode {
        "seed" => 19,
        "crash" => 17,
        "retry" => 18,
        _ => 0,
    };
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert_eq!(
        output.status.code(),
        Some(expected),
        "{mode}: {stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    stdout
}

#[test]
#[ignore = "fresh subprocess entry"]
fn cold_child() {
    let path = env::var_os("PIGIRON_RESOLVER_SQLITE").unwrap();
    let mode = env::var("PIGIRON_RESOLVER_MODE").unwrap();
    if mode == "seed" {
        let count = env::var("PIGIRON_RESOLVER_PARAMETER")
            .unwrap()
            .parse()
            .unwrap();
        setup(&SqliteStore::open(path).unwrap(), count);
        // Simulate loss of the issuance acknowledgement after the real COMMIT.
        process::exit(19);
    }
    if matches!(
        mode.as_str(),
        "bitwise" | "boxed" | "set" | "composition" | "errors" | "aggregate" | "generator"
    ) {
        let store = SqliteStore::open(path).unwrap();
        println!("PROFILE_FUEL {}", publish_profile_reply(&store, &mode));
        return;
    }
    delivery_child(Path::new(&path), &mode);
}

#[test]
fn cold_resolver_reply_replays_only_unpublished_work() {
    let fixture = Fixture::new();
    child(&fixture.path(), "seed", Some("0"));
    let control = Fixture::new();
    let control_path = control.path();
    SqliteStore::open(fixture.path())
        .unwrap()
        .backup(&control_path)
        .unwrap();
    let report = child(&control_path, "control", None);
    let metrics = report
        .lines()
        .find(|line| line.starts_with("REPLY "))
        .unwrap();
    let exact = metrics.split_whitespace().nth(1).unwrap();
    println!("{report}");

    println!("{}", child(&fixture.path(), "crash", Some(exact)));
    let store = SqliteStore::open(fixture.path()).unwrap();
    assert_eq!(
        store.reconcile(Some("intent"), "reply", true),
        Reconciliation::Unpublished
    );
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.frontier, "3");
    assert!(store.batch(&head, "reply").unwrap().is_none());
    drop(store);

    println!("{}", child(&fixture.path(), "retry", Some(exact)));
    let store = SqliteStore::open(fixture.path()).unwrap();
    assert!(matches!(
        store.reconcile(Some("intent"), "reply", true),
        Reconciliation::Committed(_)
    ));
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.frontier, "6");
    assert_batch(&store, &head, "reply", &[23, 42, 67]);
    let control_store = SqliteStore::open(&control_path).unwrap();
    assert_eq!(head, control_store.snapshot().unwrap().unwrap());
    assert_eq!(
        store.batch(&head, "reply").unwrap(),
        control_store.batch(&head, "reply").unwrap()
    );
    assert_eq!(
        persisted_points(&fixture.path()),
        persisted_points(&control_path)
    );
}

// Compare the full logical state of the two tiny rollback fixtures after publication.
// The scale test below observes only the adapter's bounded point work.
fn persisted_points(path: &Path) -> Vec<(u8, Vec<u8>, Vec<u8>)> {
    let connection = rusqlite::Connection::open(path).unwrap();
    let mut query = connection
        .prepare(
            "SELECT space, key, value FROM pigiron_record
         UNION ALL SELECT 1, key, value FROM pigiron_collection
         UNION ALL SELECT 5, key, value FROM pigiron_set_mask_pack ORDER BY 1, 2",
        )
        .unwrap();
    query
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[test]
fn cold_reject_resumes_saved_child_handler() {
    let fixture = Fixture::new();
    child(&fixture.path(), "seed", Some("0"));
    println!("{}", child(&fixture.path(), "reject", None));
    let store = SqliteStore::open(fixture.path()).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.frontier, "6");
    assert_batch(&store, &head, "reply", &[23, 42, 68]);
}

#[test]
fn cold_resolver_reply_work_is_independent_of_unrelated_reachable_map_size() {
    let mut baseline = None;
    for count in [1_024, 1_000_000] {
        let fixture = Fixture::new();
        child(&fixture.path(), "seed", Some(&count.to_string()));
        let store = SqliteStore::open(fixture.path()).unwrap();
        let head = store.snapshot().unwrap().unwrap();
        let token = recovered(&store, &head, 0).to_bytes();
        let alias = recovered(&store, &head, 1).to_bytes();
        fs::write(
            fixture.path().with_extension("tokens"),
            [token, alias].concat(),
        )
        .unwrap();
        drop(store);
        let report = child(&fixture.path(), "scale", None);
        let metrics = report
            .lines()
            .find(|line| line.starts_with("REPLY "))
            .unwrap();
        println!("{count} reachable Map entries: {metrics}");
        if let Some(baseline) = &baseline {
            assert_eq!(metrics, baseline);
        } else {
            baseline = Some(metrics.to_owned());
        }
        let store = SqliteStore::open(fixture.path()).unwrap();
        let head = store.snapshot().unwrap().unwrap();
        assert_eq!(head.frontier, "6");
        assert_batch(&store, &head, "reply", &[23, 42, 67]);
    }
}

#[test]
fn cold_bitwise_resolver_reply_resumes_the_profile_22_continuation() {
    const SETUP: &str = "
        let pending = new Promise(function (resolve) { globalThis.reply = resolve; });
        (async function () {
            let value = await pending;
            out(new Uint8Array([value ^ 15]));
        })();
    ";
    cold_profile_reply(ScriptProfile::Bitwise, "bitwise", SETUP, 37);
}

#[test]
fn cold_boxed_resolver_reply_keeps_ordinary_identity_and_internal_slots() {
    const SETUP: &str = "
        let pending = new Promise(resolve => { globalThis.reply = resolve; });
        (async function () {
            const number = new Number(-0);
            const alias = number;
            const boolean = harden(new Boolean(false));
            const bits = Number.prototype.valueOf;
            const bound = bits.bind(number);
            const flags = new Map();
            number.extra = 19;
            flags.set(number, boolean);
            Object.setPrototypeOf(number, null);
            const value = await pending;
            const correct = bits.call(alias) === 0 && 1 / bits.call(number) === -Infinity
                && 1 / bound() === -Infinity && bits === Number.prototype.valueOf
                && alias === number && Object.getPrototypeOf(alias) === null
                && flags.get(alias) === boolean && !boolean.valueOf() && Object.isFrozen(boolean)
                && Number.prototype.toString.call(value, 16) === '2a';
            out(new Uint8Array([correct ? alias.extra + value : 0]));
        })();
    ";
    cold_profile_reply(ScriptProfile::BoxedScalars, "boxed", SETUP, 61);
}

#[test]
fn cold_set_reply_sees_insertions_after_clear_and_preserves_completed_iterators() {
    const SETUP: &str = "
        const pending = new Promise(resolve => { globalThis.reply = resolve; });
        (async function () {
            const original = {};
            const source = new Set([original]);
            const cursor = harden(source.entries());
            const alias = cursor;
            const first = cursor.next();
            const finished = source.keys();
            finished.next();
            finished.next();
            const value = await pending;
            const deleted = source.delete(original);
            source.add(original);
            source.clear();
            source.add(value);
            source.clear();
            source.add(source);
            const pair = alias.next();
            const correct = original === first.value[0] && original === first.value[1]
                && deleted && alias === cursor && Object.isFrozen(cursor)
                && source.size === 1 && source.has(source) && !source.has(value)
                && !pair.done && pair.value[0] === source && pair.value[1] === source
                && finished.next().done && cursor.next().done;
            out(new Uint8Array([correct ? value : 0]));
        })();
    ";
    cold_profile_reply(ScriptProfile::DurableSet, "set", SETUP, 42);
}

#[test]
fn cold_composition_reply_preserves_result_order_member_identity_and_intrinsics() {
    const SETUP: &str = "
        const gate = new Promise(resolve => { globalThis.reply = resolve; });
        (async function () {
            const key = {};
            const a = new Set([key, 2]);
            const b = new Set([2, 1]);
            const result = a.symmetricDifference(b);
            const cursor = result.values();
            const first = cursor.next();
            const intersect = Set.prototype.intersection;
            const value = await gate;
            a.clear();
            b.add(key);
            const selected = intersect.call(result, b);
            const next = cursor.next();
            const ok = first.value === key && next.value === 1 && cursor.next().done
                && selected.size === 2 && selected.has(key) && selected.has(1)
                && !result.has(2) && intersect === Set.prototype.intersection
                && Object.getPrototypeOf(result) === Set.prototype;
            out(new Uint8Array([ok ? value + selected.size : 0]));
        })();
    ";
    cold_profile_reply(ScriptProfile::SetComposition, "composition", SETUP, 44);
}

#[test]
fn cold_native_error_reply_preserves_the_thrown_object_and_its_cyclic_cause() {
    const SETUP: &str = r#"
        const gate = new Promise(resolve => { globalThis.reply = resolve; });
        (async function () {
            const reason = new URIError('\ud800', { cause: {} });
            reason.cause.reason = reason;
            Object.setPrototypeOf(reason, null);
            const value = await gate;
            try { await Promise.reject(reason); }
            catch (caught) {
                const ok = caught === reason && caught.cause.reason === caught
                    && caught.message === '\ud800' && Object.getPrototypeOf(caught) === null
                    && Object.prototype.toString.call(caught) === '[object Error]';
                out(new Uint8Array([ok ? value + 3 : 0]));
            }
        })();
    "#;
    cold_profile_reply(ScriptProfile::NativeErrors, "errors", SETUP, 45);
}

#[test]
fn aggregate_error_survives_resolver_delivery_and_preserves_shared_entries() {
    const SETUP: &str = r#"
        const gate = new Promise(resolve => { globalThis.reply = resolve; });
        (async function () {
            const key = {};
            const error = AggregateError([key, undefined, key], 'aggregate', { cause: key });
            key.owner = error;
            const saved = error.errors;
            Object.setPrototypeOf(error, null);
            harden(saved);
            const value = await gate;
            try { await Promise.reject(error); }
            catch (caught) {
                const ok = caught === error && caught.errors === saved && saved.length === 3
                    && saved[0] === key && saved[2] === key && key.owner === caught
                    && saved[1] === undefined && Object.prototype.hasOwnProperty.call(saved, '1')
                    && caught.cause === key && caught.message === 'aggregate'
                    && Object.getPrototypeOf(caught) === null && Object.isFrozen(saved)
                    && Object.prototype.toString.call(caught) === '[object Error]';
                out(new Uint8Array([ok ? value + saved.length : 0]));
            }
        })();
    "#;
    cold_profile_reply(ScriptProfile::AggregateError, "aggregate", SETUP, 45);
}

#[test]
fn generator_pending_return_survives_native_restart_inside_finally() {
    const SETUP: &str = r#"
        const gate = new Promise(resolve => { globalThis.reply = resolve; });
        const first = { value: 'first', done: false }, end = {}, sentinel = {};
        let calls = 0, caught = 0;
        const iterable = { [Symbol.iterator]() { return this; },
            next(x) { calls++; return first; } };
        function* sequence() {
            try { yield* iterable; }
            finally {
                try { yield 'closing'; }
                catch (e) { if (e === sentinel) caught++; }
                yield end;
            }
        }
        const g = Object.freeze(sequence());
        const alias = g;
        const initial = g.next('ignored');
        const closing = g.return(end);
        (async function () {
            const amount = await gate;
            const middle = alias.throw(sentinel);
            const last = g.next();
            const ok = alias === g && Object.isFrozen(g) && initial === first
                && closing.value === 'closing' && !closing.done && calls === 1
                && caught === 1 && !middle.done && middle.value === end
                && last.done && last.value === end && g.next().done;
            out(new Uint8Array([ok ? amount + calls + caught : 0]));
        })();
    "#;
    cold_profile_reply(ScriptProfile::Generators, "generator", SETUP, 44);
}

#[cfg(feature = "checkpoint-transfer")]
#[test]
fn transferred_consumer_reply_resumes_named_async_recursion() {
    check_transferred_consumer_reply(
        ScriptProfile::NamedAsyncFunctions52,
        "named-async",
        pigiron::store::NAMED_ASYNC_FUNCTIONS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
        43,
        "
        const gate = new Promise(resolve => { globalThis.reply = resolve; });
        const task = async function recurse(depth) {
            if (depth === 0) return recurse === task ? 1 : 99;
            const received = await gate;
            return received + await recurse(0);
        };
        task(1).then(value => out(new Uint8Array([value])));
        ",
    );
}

#[cfg(feature = "checkpoint-transfer")]
// check: ARRRED-REPLAY-1
#[test]
fn transferred_consumer_reply_recovers_the_two_original_reducers() {
    check_transferred_consumer_reply(
        ScriptProfile::ArrayReduction53,
        "array-reduction",
        pigiron::store::ARRAY_REDUCTION_CONSUMER_MESSAGE_DELIVERY_FORMAT,
        10,
        "
        const left = Array.prototype.reduce, right = Array.prototype.reduceRight;
        const a = [1, 2];
        new Promise(resolve => { globalThis.reply = resolve; }).then(n => {
            function digits(previous, next) { return previous * 10 + next; }
            const ok = left === a.reduce && right === a.reduceRight && left !== right;
            out(new Uint8Array([ok ? n - left.call(a, digits) - right.call(a, digits) + 1 : 0]));
        });
        ",
    );
}

#[cfg(feature = "checkpoint-transfer")]
fn check_transferred_consumer_reply(
    profile: ScriptProfile,
    mode: &str,
    expected_format: &str,
    expected: u8,
    setup: &str,
) {
    let source_dir = Fixture::new();
    let target_dir = Fixture::new();
    let source = SqliteStore::open(source_dir.path()).unwrap();
    assert_eq!(
        provision_profile_reply(&source, profile, setup),
        expected_format
    );
    let enrollment = "19".repeat(32);
    let handoff = source.export_transfer(&enrollment).unwrap();
    let target = SqliteStore::open(target_dir.path()).unwrap();
    target.import_transfer(&handoff, &enrollment).unwrap();
    drop(target);
    let target = SqliteStore::open(target_dir.path()).unwrap();
    assert_eq!(
        publish_profile_reply(&source, mode),
        publish_profile_reply(&target, mode)
    );
    for store in [&source, &target] {
        let head = store.snapshot().unwrap().unwrap();
        assert_batch(store, &head, "resumed", &[expected]);
    }
}

fn cold_profile_reply(profile: ScriptProfile, mode: &str, setup: &str, expected: u8) {
    let warm_fixture = Fixture::new();
    let warm = SqliteStore::open(warm_fixture.path()).unwrap();
    let format = provision_profile_reply(&warm, profile, setup);
    let expected_fuel = publish_profile_reply(&warm, mode);
    let warm_head = warm.snapshot().unwrap().unwrap();
    assert_batch(&warm, &warm_head, "resumed", &[expected]);

    let fixture = Fixture::new();
    let path = fixture.path();
    let store = SqliteStore::open(&path).unwrap();
    assert_eq!(provision_profile_reply(&store, profile, setup), format);
    drop(store);
    let report = child(&path, mode, None);
    let measured = report
        .lines()
        .find_map(|line| line.strip_prefix("PROFILE_FUEL "))
        .unwrap()
        .parse::<u64>()
        .unwrap();
    assert_eq!(measured, expected_fuel);
    let store = SqliteStore::open(&path).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(warm_head, head);
    assert_eq!(
        warm.batch(&warm_head, "resumed").unwrap(),
        store.batch(&head, "resumed").unwrap()
    );
    assert_eq!(
        persisted_points(&warm_fixture.path()),
        persisted_points(&path)
    );
    assert_eq!(head.format_version, format);
    assert_eq!(head.frontier, "3");
    assert_batch(&store, &head, "resumed", &[expected]);
    assert!(
        recover_resolver(&store, &head, ORIGIN, NonZeroU128::new(1).unwrap())
            .unwrap()
            .is_none()
    );
}

fn provision_profile_reply(
    store: &SqliteStore,
    profile: ScriptProfile,
    setup: &str,
) -> &'static str {
    use pigiron::store::{
        BOXED_SCALARS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
        DURABLE_SET_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    };
    use pigiron::vm::{
        create_boxed_scalars_compartment, create_durable_set_compartment,
        create_set_composition_compartment,
    };

    const CLEAR: &str = "globalThis.reply = undefined;";
    let mut group = store.begin(None).unwrap();
    initialize_consumer_for_profile(&mut group, LINEAGE, profile).unwrap();
    assert_eq!(
        initialize_consumer(&mut group, LINEAGE).unwrap_err().kind,
        StoreErrorKind::UnsupportedFormat
    );
    assert!(create_exponentiation_compartment(&mut group, 1, &[]).is_err());
    let globals = [Endowment {
        name: "out".into(),
        tag: TAG,
    }];
    let (format, schedule) = match profile {
        ScriptProfile::Bitwise => {
            create_bitwise_compartment(&mut group, 1, &globals).unwrap();
            (
                BITWISE_CONSUMER_MESSAGE_DELIVERY_FORMAT,
                "pigiron-script-work-22",
            )
        }
        ScriptProfile::BoxedScalars => {
            create_boxed_scalars_compartment(&mut group, 1, &globals).unwrap();
            (
                BOXED_SCALARS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
                "pigiron-script-work-23",
            )
        }
        ScriptProfile::DurableSet => {
            create_durable_set_compartment(&mut group, 1, &globals).unwrap();
            (
                DURABLE_SET_CONSUMER_MESSAGE_DELIVERY_FORMAT,
                "pigiron-script-work-24",
            )
        }
        ScriptProfile::SetComposition => {
            create_set_composition_compartment(&mut group, 1, &globals).unwrap();
            (
                pigiron::store::SET_COMPOSITION_CONSUMER_MESSAGE_DELIVERY_FORMAT,
                "pigiron-script-work-25",
            )
        }
        ScriptProfile::NativeErrors => {
            pigiron::vm::create_native_errors_compartment(&mut group, 1, &globals).unwrap();
            (
                pigiron::store::NATIVE_ERRORS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
                "pigiron-script-work-26",
            )
        }
        ScriptProfile::AggregateError => {
            pigiron::vm::create_aggregate_error_compartment(&mut group, 1, &globals).unwrap();
            (
                pigiron::store::AGGREGATE_ERROR_CONSUMER_MESSAGE_DELIVERY_FORMAT,
                "pigiron-script-work-27",
            )
        }
        ScriptProfile::Generators => {
            pigiron::vm::create_generators_compartment(&mut group, 1, &globals).unwrap();
            (
                pigiron::store::GENERATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
                "pigiron-script-work-28",
            )
        }
        ScriptProfile::NamedAsyncFunctions52 => {
            pigiron::vm::create_named_async_functions_compartment(&mut group, 1, &globals).unwrap();
            (
                pigiron::store::NAMED_ASYNC_FUNCTIONS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
                profile.schedule(),
            )
        }
        ScriptProfile::ArrayReduction53 => {
            pigiron::vm::create_array_reduction_compartment(&mut group, 1, &globals).unwrap();
            (
                pigiron::store::ARRAY_REDUCTION_CONSUMER_MESSAGE_DELIVERY_FORMAT,
                profile.schedule(),
            )
        }
        _ => panic!("unexpected fixture profile"),
    };

    let old_artifact = compile_artifact_for_profile(CLEAR, PROFILE).unwrap();
    assert!(install_for_profile(&mut group, 1, &old_artifact, PROFILE).is_err());
    for source in [setup, CLEAR] {
        let artifact = compile_artifact_for_profile(source, profile).unwrap();
        install_for_profile(&mut group, 1, &artifact, profile).unwrap();
        let DeliveryProgress::Quiescent { fuel } =
            run_delivery(&mut group, 1, source, BUDGET).unwrap()
        else {
            panic!("Script did not quiesce");
        };
        assert_eq!(fuel.schedule, schedule);
        if source == setup {
            assert!(retain_resolver(
                &mut group,
                ORIGIN,
                &units("reply"),
                PinEntropy::new([5; 16]),
                "pending"
            )
            .unwrap()
            .is_some());
        }
    }
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "pending".into(),
                format_version: format.into(),
                consumer: 1u128.to_be_bytes().to_vec(),
            },
            &[]
        ),
        Publication::Committed(_)
    ));
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(store.batch(&head, "pending").unwrap(), None);
    let mut wrong_head = head.clone();
    wrong_head.format_version = FORMAT.into();
    assert!(matches!(open_consumer(store, &wrong_head, LINEAGE),
        Err(error) if error.kind == StoreErrorKind::UnsupportedFormat
    ));
    format
}

fn publish_profile_reply(store: &SqliteStore, mode: &str) -> u64 {
    let head = store.snapshot().unwrap().unwrap();
    let token = recovered(store, &head, 0);
    let mut group = open_consumer(store, &head, LINEAGE).unwrap();
    let DeliveryProgress::Quiescent { fuel } =
        run_resolver_delivery(&mut group, ORIGIN, &token, REPLY, BUDGET).unwrap()
    else {
        panic!("profile reply did not quiesce");
    };
    let schedule = match mode {
        "bitwise" => BITWISE_CONSUMER_INVOKE_SCHEDULE,
        "boxed" => "pigiron-script-work-23+consumer-invoke-1",
        "set" => "pigiron-script-work-24+consumer-invoke-1",
        "composition" => "pigiron-script-work-25+consumer-invoke-1",
        "errors" => "pigiron-script-work-26+consumer-invoke-1",
        "aggregate" => "pigiron-script-work-27+consumer-invoke-1",
        "generator" => "pigiron-script-work-28+consumer-invoke-1",
        "named-async" => pigiron::vm::NAMED_ASYNC_FUNCTIONS_CONSUMER_INVOKE_SCHEDULE,
        "array-reduction" => pigiron::vm::ARRAY_REDUCTION_CONSUMER_INVOKE_SCHEDULE,
        _ => panic!("unexpected fixture mode"),
    };
    assert_eq!(fuel.schedule, schedule);
    assert!(release_resolver(&mut group, ORIGIN, &token).unwrap());
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "resumed".into(),
                format_version: head.format_version,
                consumer: head.consumer,
            },
            &[]
        ),
        Publication::Committed(_)
    ));
    fuel.consumed
}
