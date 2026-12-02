#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{env, path::Path, process::Command};

use pigiron::{
    heap::{encode_value, Heap, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{
        Change, Head, NextHead, Output, PointKey, Publication, Space, StoreError, StoreErrorKind,
        StoreGroup,
    },
    vm::{
        admit_guest_compartment, compartment_global, create_template_literals_compartment,
        initialize_consumer_for_profile, open_consumer, run_delivery, DeliveryProgress, Endowment,
        Lineage,
    },
};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const PROFILE: ScriptProfile = ScriptProfile::TemplateLiterals;
const FORMAT: &str = "30+consumer-invoke-1";
const SCHEDULE: &str = "pigiron-script-work-30";
const LIMIT: u64 = 100_000;
const PREFIX: &[u8] = b"script-template-site/";
const OUT: u32 = 30;
const SHARED: &str = "tag`x`";
const COMMENT: &str = "tag`x` // separate Code digest";
const FACTORIES: &str = r#"
    [
        () => [() => tag`x`, () => tag`x`],
        () => tag`x`,
        () => tag`x`,
        () => globalThis.marker,
        () => [tag`x`, tag`x`]
    ];
"#;
const SETUP: &str = r#"
    globalThis.marker = 17;
    function tag(s) {
        if (marker !== 17 || this !== undefined) throw 101;
        return s;
    }
    var a = new Compartment({ tag }), b = new Compartment({ tag }), ungranted = new Compartment({ tag });
    a.globalThis.marker = 21;
    b.globalThis.marker = 22;
    var current = a, last, cookedAlias, rawAlias, first, warmSecond;
    function emit(byte) { out(new Uint8Array([byte])); }
    function check(ok) { if (!ok) throw 102; }
    function frozenPair(s) {
        const raw = Object.getOwnPropertyDescriptor(s, 'raw');
        const cookedIndex = Object.getOwnPropertyDescriptor(s, '0');
        const rawIndex = Object.getOwnPropertyDescriptor(s.raw, '0');
        const cookedLength = Object.getOwnPropertyDescriptor(s, 'length');
        const rawLength = Object.getOwnPropertyDescriptor(s.raw, 'length');
        return s !== s.raw && Array.isArray(s) && Array.isArray(s.raw)
            && Object.getPrototypeOf(s) === Array.prototype
            && Object.getPrototypeOf(s.raw) === Array.prototype
            && Object.isFrozen(s) && Object.isFrozen(s.raw)
            && Reflect.ownKeys(s).join(',') === '0,length,raw'
            && Reflect.ownKeys(s.raw).join(',') === '0,length'
            && raw.value === s.raw && !raw.writable && !raw.enumerable && !raw.configurable
            && cookedIndex.value === 'x' && !cookedIndex.writable && cookedIndex.enumerable
            && !cookedIndex.configurable
            && rawIndex.value === 'x' && !rawIndex.writable && rawIndex.enumerable
            && !rawIndex.configurable
            && cookedLength.value === 1 && !cookedLength.writable && !cookedLength.enumerable
            && !cookedLength.configurable
            && rawLength.value === 1 && !rawLength.writable && !rawLength.enumerable
            && !rawLength.configurable;
    }
"#;
const CAUGHT: &str = r#"
    (function () {
        const sentinel = {};
        try {
            (s => {
                if (globalThis.caughtPair !== undefined) check(globalThis.caughtPair === s);
                globalThis.caughtPair = s;
                emit(26);
                throw sentinel;
            })`x`;
        } catch (reason) {
            check(reason === sentinel && frozenPair(globalThis.caughtPair));
            emit(27);
        }
    })();
"#;
const MEASURED: &str = "globalThis.last = current.evaluate('tag`x`'); emit(1);";
const SUSPEND: &str = r#"
    var settle, reject, pending = new Promise((good, bad) => { settle = good; reject = bad; });
    var arg = {}, receiver, saved, holder, untagged, generator, tagged;
    function* makeGenerator() {
        try {
            const text = `G${hint}${yield}${(emit(11), 'end')}`;
            check(text === 'Gstring7end');
        } finally {
            emit(12);
        }
    }
    function* makeTaggedGenerator() {
        try {
            taggedHolder.tag`G${(emit(20), arg)}${yield}${(emit(21), arg)}end`;
        } finally {
            emit(23);
        }
    }
    var taggedReceiver = { get tag() {
        emit(24);
        return function (s, a, b, c) {
            check(this === taggedReceiver && marker === 17 && s[0] === 'G'
                && a === arg && b === 7 && c === arg);
            emit(22);
        };
    } };
    var taggedHolder = taggedReceiver;
    var hint = { [Symbol.toPrimitive](key) { check(key === 'string'); emit(4); return key; } };
    receiver = {
        get tag() {
            emit(2);
            return function (s, a, b, c) {
                check(this === receiver && marker === 17 && a === arg && b === 7 && c === arg);
                check(s[0] === 'T' && s.raw[3] === 'end' && Object.isFrozen(s));
                saved = [s, s.raw, a];
                globalThis.completedCooked = s;
                emit(9);
            };
        }
    };
    holder = receiver;
    (async function () {
        try {
            holder.tag`T${(emit(3), arg)}${await pending}${(emit(8), arg)}end`;
        } catch (reason) {
            check(reason === arg);
            emit(13);
        } finally {
            emit(10);
        }
    })();
    (async function () {
        try {
            untagged = `U${hint}${await pending}${(emit(7), 'end')}`;
            check(untagged === 'Ustring7end');
        } catch (reason) {
            check(reason === arg);
            emit(14);
        } finally {
            emit(15);
        }
    })();
    holder = { tag() { throw 103; } };
    generator = makeGenerator();
    const firstStep = generator.next();
    check(firstStep.value === undefined && !firstStep.done);
    tagged = makeTaggedGenerator();
    const taggedFirstStep = tagged.next();
    check(taggedFirstStep.value === undefined && !taggedFirstStep.done);
    taggedHolder = { tag() { throw 104; } };
"#;

const COMPLETE: &str = r#"
    const step = generator.next(7);
    check(step.done && step.value === undefined);
    const taggedStep = tagged.next(7);
    check(taggedStep.done && taggedStep.value === undefined);
    emit(6);
    settle(7);
"#;
const REJECT: &str = r#"
    try { generator.throw(arg); check(false); }
    catch (reason) { check(reason === arg); emit(16); }
    try { tagged.throw(arg); check(false); }
    catch (reason) { check(reason === arg); emit(25); }
    reject(arg);
"#;
const RETURN: &str = r#"
    const step = generator.return(arg);
    check(step.done && step.value === arg);
    const taggedStep = tagged.return(arg);
    check(taggedStep.done && taggedStep.value === arg);
    emit(17);
    settle(7);
"#;
const CHECK_NORMAL: &str = r#"
    check(saved[0].raw === saved[1] && saved[2] === arg && untagged === 'Ustring7end');
    emit(18);
"#;
const CHECK_REJECTED: &str = r#"
    check(saved === undefined && untagged === undefined);
    emit(18);
"#;

fn identity_check() -> String {
    format!(
        r#"
        check(cookedAlias === last && rawAlias === last.raw && frozenPair(last));
        const second = b.evaluate({FACTORIES:?});
        const cohorts = [first[0](), first[0](), second[0](), second[0]()];
        const x = cohorts[0][0](), y = cohorts[0][1]();
        check(first[3]() === 21 && warmSecond[3]() === 22 && second[3]() === 22);
        const sameBody = first[4](), sameBodyOther = second[4]();
        check(sameBody[0] !== sameBody[1] && sameBody[0].raw !== sameBody[1].raw);
        check(sameBody[0] === sameBodyOther[0] && sameBody[1] === sameBodyOther[1]);
        check(x !== y && x.raw !== y.raw && x !== last && y !== last);
        for (const pair of cohorts) {{
            check(pair[0]() === x && pair[1]() === y);
        }}
        const f = first[1](), g = first[2]();
        check(f !== g && f.raw !== g.raw && f !== x && g !== y);
        check(second[1]() === f && second[2]() === g);
        check(a.evaluate({SHARED:?}) === last && b.evaluate({SHARED:?}) === last);
        const other = b.evaluate({COMMENT:?});
        check(other !== last && other.raw !== rawAlias && frozenPair(other));
        let denied = 0;
        try {{ ungranted.evaluate({SHARED:?}); }} catch (e) {{
            if (e instanceof SyntaxError) denied += 1;
        }}
        try {{ a.evaluate({COMMENT:?}); }} catch (e) {{
            if (e instanceof SyntaxError) denied += 1;
        }}
        check(denied === 2);
        emit(19);
        "#
    )
}

fn save_aliases() -> String {
    format!(
        "cookedAlias = last; rawAlias = last.raw; first = a.evaluate({FACTORIES:?}); \
         check(frozenPair(last) && a.evaluate({SHARED:?}) === last); \
         warmSecond = b.evaluate({FACTORIES:?}); \
         check(first[0]()[0]() === first[0]()[0]() && first[0]()[0]() === warmSecond[0]()[0]()); \
         current = b; emit(5);"
    )
}

fn lineage(id: u8) -> Lineage {
    Lineage::new([id; 32])
}

fn publish(group: impl StoreGroup, revision: &str) {
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: FORMAT.into(),
                consumer: Vec::new(),
            },
            &[]
        ),
        Publication::Committed(_)
    ));
}

fn run(group: &mut impl StoreGroup, source: &str, budget: u64) -> u64 {
    match run_delivery(group, 1, source, budget).unwrap() {
        DeliveryProgress::Quiescent { fuel } => {
            assert_eq!(fuel.schedule, SCHEDULE);
            fuel.consumed
        }
        progress => panic!("{source}: {progress:?}"),
    }
}

fn setup(store: &SqliteStore, id: u8) {
    let mut group = store.begin(None).unwrap();
    initialize_consumer_for_profile(&mut group, lineage(id), PROFILE).unwrap();
    create_template_literals_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: OUT,
        }],
    )
    .unwrap();
    let check_identity = identity_check();
    let save = save_aliases();
    for source in [
        SETUP,
        MEASURED,
        CAUGHT,
        &save,
        &check_identity,
        SUSPEND,
        COMPLETE,
        REJECT,
        RETURN,
        CHECK_NORMAL,
        CHECK_REJECTED,
    ] {
        let artifact = compile_artifact_for_profile(source, PROFILE)
            .unwrap_or_else(|error| panic!("compile {source}: {error:?}"));
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    run(&mut group, SETUP, LIMIT);
    for (target, source) in [
        ("a", SHARED),
        ("b", SHARED),
        ("a", FACTORIES),
        ("b", FACTORIES),
        ("b", COMMENT),
    ] {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        admit_guest_compartment(&mut group, 1, target, &artifact).unwrap();
    }
    assert!(matches!(
        run_delivery(&mut group, 1, SHARED, LIMIT).unwrap(),
        DeliveryProgress::Rejected
    ));
    publish(group, "setup");
}

fn head(store: &SqliteStore) -> Head {
    store.snapshot().unwrap().unwrap()
}

fn batch(store: &SqliteStore, revision: &str, expected: &[u8]) {
    let records = store.batch(&head(store), revision).unwrap().unwrap();
    assert_eq!(records.len(), expected.len());
    for (index, (record, byte)) in records.iter().zip(expected).enumerate() {
        assert_eq!(record.revision, revision);
        assert_eq!(record.ordinal, index as u64);
        assert_eq!(record.tag, OUT);
        assert_eq!(record.payload, [*byte]);
    }
}

fn measure(store: &SqliteStore, id: u8, exact: Option<u64>, short: bool) -> u64 {
    let before = head(store);
    let revision = if before.revision == "setup" {
        "miss"
    } else {
        "hit"
    };
    let mut group = open_consumer(store, &before, lineage(id)).unwrap();
    if short {
        let exact = exact.unwrap();
        assert!(matches!(
            run_delivery(&mut group, 1, MEASURED, exact - 1).unwrap(),
            DeliveryProgress::FuelExhausted { fuel } if fuel.consumed < exact && fuel.schedule == SCHEDULE
        ));
        assert_eq!(head(store), before);
        assert_eq!(store.batch(&before, revision).unwrap(), None);
        return 0;
    }
    let fuel = run(&mut group, MEASURED, exact.unwrap_or(LIMIT));
    assert_eq!(fuel, exact.unwrap_or(fuel));
    publish(group, revision);
    batch(store, revision, &[1]);
    fuel
}

fn suspend(store: &SqliteStore, id: u8) {
    let mut group = open_consumer(store, &head(store), lineage(id)).unwrap();
    run(&mut group, &save_aliases(), LIMIT);
    run(&mut group, SUSPEND, LIMIT);
    publish(group, "suspended");
    batch(store, "suspended", &[5, 2, 3, 4, 4, 24, 20]);
}

fn resume(store: &SqliteStore, id: u8, mode: &str, exact: Option<u64>) -> u64 {
    let mut group = open_consumer(store, &head(store), lineage(id)).unwrap();
    // Reprime through the original grant and aliases before driving the suspended jobs.
    run(&mut group, &identity_check(), LIMIT);
    let (source, check, effects): (_, _, &[_]) = match mode {
        "next" => (
            COMPLETE,
            CHECK_NORMAL,
            &[11, 12, 21, 22, 23, 6, 8, 9, 10, 7, 15],
        ),
        "throw" => (REJECT, CHECK_REJECTED, &[12, 16, 23, 25, 13, 10, 14, 15]),
        "return" => (RETURN, CHECK_NORMAL, &[12, 23, 17, 8, 9, 10, 7, 15]),
        _ => panic!("{mode}"),
    };
    let fuel = run(&mut group, source, exact.unwrap_or(LIMIT));
    assert_eq!(fuel, exact.unwrap_or(fuel));
    run(&mut group, check, LIMIT);
    publish(group, "resumed");
    batch(store, "resumed", &[&[19], effects, &[18]].concat());
    fuel
}

type Point = (u8, Vec<u8>, Vec<u8>);

fn points(path: &Path) -> Vec<Point> {
    let db = rusqlite::Connection::open(path).unwrap();
    let mut query = db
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

#[derive(Debug, Eq, PartialEq)]
struct Site {
    digest: [u8; 32],
    function: u32,
    offset: u32,
    cooked: u64,
}

fn sites(path: &Path) -> Vec<Site> {
    points(path)
        .into_iter()
        .filter_map(|(space, key, value)| {
            let payload = key.strip_prefix(PREFIX)?;
            assert_eq!(space, Space::Execution as u8);
            assert_eq!(key.len(), 61);
            let cooked = u64::from_be_bytes(value.try_into().unwrap());
            assert_ne!(cooked, 0);
            Some(Site {
                digest: payload[..32].try_into().unwrap(),
                function: u32::from_be_bytes(payload[32..36].try_into().unwrap()),
                offset: u32::from_be_bytes(payload[36..].try_into().unwrap()),
                cooked,
            })
        })
        .collect()
}

struct Observation<G> {
    inner: cold::Observed<G>,
    lineage: [u8; 32],
}

impl<G: StoreGroup> StoreGroup for Observation<G> {
    fn checkpoint_format(&self) -> &str {
        self.inner.checkpoint_format()
    }
    fn consumer_lineage(&self) -> Option<[u8; 32]> {
        Some(self.lineage)
    }
    fn fail_group(&mut self) {
        self.inner.fail_group();
    }
    fn stage_group(&mut self, changes: &[Change]) -> Result<(), StoreError> {
        self.inner.stage_group(changes)
    }
    fn begin_delivery(&mut self) -> Result<(), StoreError> {
        self.inner.begin_delivery()
    }
    fn stage(&mut self, changes: &[Change], outputs: &[Output]) -> Result<(), StoreError> {
        self.inner.stage(changes, outputs)
    }
    fn read(&mut self, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
        self.inner.read(keys)
    }
    fn read_bounded(
        &mut self,
        key: &PointKey,
        max_bytes: usize,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        self.inner.read_bounded(key, max_bytes)
    }
    fn finish_delivery(&mut self) -> Result<(), StoreError> {
        self.inner.finish_delivery()
    }
    fn discard_delivery(&mut self) -> Result<(), StoreError> {
        self.inner.discard_delivery()
    }
    fn discard(self) -> Result<(), StoreError> {
        self.inner.discard()
    }
    fn commit(self, next: NextHead, retire: &[String]) -> Publication {
        self.inner.commit(next, retire)
    }
}

fn trace_hit(store: &SqliteStore, id: u8, cooked: u64) -> (u64, usize) {
    let opened = open_consumer(store, &head(store), lineage(id)).unwrap();
    let verified_lineage = opened.consumer_lineage().unwrap();
    let mut group = Observation {
        inner: cold::Observed::new(opened),
        lineage: verified_lineage,
    };
    let fuel = run(&mut group, MEASURED, LIMIT);
    let reads = &group.inner.trace.reads;
    let lookups = reads
        .iter()
        .enumerate()
        .filter(|(_, (point, _))| point.space == Space::Execution && point.key.starts_with(PREFIX))
        .collect::<Vec<_>>();
    assert_eq!(lookups.len(), 1);
    let (position, (lookup, width)) = lookups[0];
    assert_eq!(*width, Some(8));
    assert_eq!(&lookup.key[21..53], &digest(SHARED));
    let (kind, length) = &reads[position + 1];
    assert_eq!(kind.space, Space::Heap);
    assert_eq!(kind.key, [&[1][..], &cooked.to_be_bytes()].concat());
    assert_eq!(*length, Some(5));
    assert!(group
        .inner
        .trace
        .writes
        .iter()
        .all(|(point, _)| point.space != Space::Execution || !point.key.starts_with(PREFIX)));
    (fuel, group.inner.trace.reads.len())
}

fn assert_completed_array(store: &SqliteStore, path: &Path, mode: &str) {
    let mut group = open_consumer(store, &head(store), lineage(30)).unwrap();
    let global = compartment_global(&mut group, 1).unwrap().unwrap();
    let name = "completedCooked".encode_utf16().collect::<Vec<_>>();
    let completed = Heap::new(&mut group).get_property(global, &name).unwrap();
    if mode == "throw" {
        assert_eq!(completed, Value::Undefined);
    } else {
        let Value::Object(id) = completed else {
            panic!("{completed:?}")
        };
        let suspended_digest = digest(SUSPEND);
        let inputs = sites(path);
        assert_eq!(
            inputs
                .iter()
                .filter(|site| site.digest == suspended_digest)
                .count(),
            2
        );
        assert!(inputs.iter().any(|site| site.digest == suspended_digest
            && site.cooked == u64::from_be_bytes(id.to_bytes())));
    }
}

fn digest(source: &str) -> [u8; 32] {
    compile_artifact_for_profile(source, PROFILE)
        .unwrap()
        .identity()
}

#[test]
#[ignore = "fresh process entry"]
fn template_sqlite_child() {
    let path = env::var_os("PIGIRON_TEMPLATE_SQLITE").unwrap();
    let mode = env::var("PIGIRON_TEMPLATE_STEP").unwrap();
    let exact = env::var("PIGIRON_TEMPLATE_FUEL").unwrap().parse().ok();
    let store = SqliteStore::open(path).unwrap();
    match mode.as_str() {
        "setup" => setup(&store, 30),
        "short" => {
            measure(&store, 30, exact, true);
        }
        "measure" => {
            measure(&store, 30, exact, false);
        }
        "suspend" => suspend(&store, 30),
        mode => {
            resume(&store, 30, mode, exact);
        }
    }
}

fn child(path: &Path, mode: &str, fuel: Option<u64>) {
    let child = Command::new(env::current_exe().unwrap())
        .args([
            "--exact",
            "template_sqlite_child",
            "--ignored",
            "--nocapture",
        ])
        .env("PIGIRON_TEMPLATE_SQLITE", path)
        .env("PIGIRON_TEMPLATE_STEP", mode)
        .env(
            "PIGIRON_TEMPLATE_FUEL",
            fuel.map(|n| n.to_string()).unwrap_or_default(),
        )
        .output()
        .unwrap();
    assert!(
        child.status.success(),
        "{mode}:\n{}\n{}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );
}

#[test]
fn cached_templates_preserve_realm_identity_and_await_operands_across_processes() {
    for mode in ["next", "throw", "return"] {
        let warm_fixture = cold::Fixture::new();
        let warm_path = warm_fixture.path();
        let warm = SqliteStore::open(&warm_path).unwrap();
        let cold_fixture = cold::Fixture::new();
        let cold_path = cold_fixture.path();
        setup(&warm, 30);
        child(&cold_path, "setup", None);

        let miss = measure(&warm, 30, None, false);
        let before = points(&cold_path);
        assert!(sites(&cold_path).is_empty());
        child(&cold_path, "short", Some(miss));
        assert_eq!(points(&cold_path), before);
        child(&cold_path, "measure", Some(miss));
        let first_site = sites(&cold_path);
        assert_eq!(first_site.len(), 1);
        assert_eq!(first_site[0].digest, digest(SHARED));
        assert_eq!(first_site[0].function, 0);
        assert_eq!(points(&cold_path), points(&warm_path));

        let single_site_trace = trace_hit(&warm, 30, first_site[0].cooked);
        suspend(&warm, 30);
        child(&cold_path, "suspend", None);
        assert_eq!(points(&cold_path), points(&warm_path));

        assert_eq!(
            trace_hit(&warm, 30, first_site[0].cooked),
            single_site_trace
        );
        let hit = measure(&warm, 30, None, false);
        // The registry specifies 11 extra credits on this miss and 2 on a hit.
        assert_eq!((miss, hit), (100, 91));
        let before = points(&cold_path);
        child(&cold_path, "short", Some(hit));
        assert_eq!(points(&cold_path), before);
        child(&cold_path, "measure", Some(hit));
        assert_eq!(points(&cold_path), points(&warm_path));

        let fuel = resume(&warm, 30, mode, None);
        child(&cold_path, mode, Some(fuel));
        let cold = SqliteStore::open(&cold_path).unwrap();
        assert_eq!(head(&cold), head(&warm));
        assert_eq!(points(&cold_path), points(&warm_path));
        assert_completed_array(&cold, &cold_path, mode);
        assert_eq!(
            trace_hit(&cold, 30, first_site[0].cooked),
            single_site_trace
        );
        let registry = sites(&cold_path);
        let distinct_artifact = registry
            .iter()
            .find(|site| site.digest == digest(COMMENT))
            .unwrap();
        assert_ne!(distinct_artifact.digest, first_site[0].digest);
        assert_eq!(distinct_artifact.function, first_site[0].function);
        assert_eq!(distinct_artifact.offset, first_site[0].offset);
        assert_ne!(distinct_artifact.cooked, first_site[0].cooked);
        let factory_digest = digest(FACTORIES);
        let factory_sites: Vec<_> = registry
            .iter()
            .filter(|site| site.digest == factory_digest)
            .collect();
        assert_eq!(factory_sites.len(), 6);
        let mut unique = Vec::new();
        let mut pairs = Vec::new();
        for site in &factory_sites {
            if factory_sites
                .iter()
                .filter(|other| other.function == site.function)
                .count()
                == 1
            {
                unique.push(site);
            } else {
                pairs.push(site);
            }
        }
        assert_eq!(unique.len(), 4);
        assert!(unique.iter().all(|site| site.offset == unique[0].offset));
        assert_eq!(pairs.len(), 2);
        assert_eq!(pairs[0].function, pairs[1].function);
        assert_ne!(pairs[0].offset, pairs[1].offset);

        if mode == "next" {
            let realm = cold::Fixture::new();
            let independent = SqliteStore::open(realm.path()).unwrap();
            setup(&independent, 31);
            assert!(open_consumer(&independent, &head(&independent), lineage(30)).is_err());
            assert!(sites(&realm.path()).is_empty());
            measure(&independent, 31, Some(miss), false);
            assert_eq!(sites(&realm.path()), first_site);
        }
    }
}

#[test]
fn a_malformed_cache_point_fails_before_publishing_a_cold_hit() {
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    let store = SqliteStore::open(&path).unwrap();
    setup(&store, 30);
    measure(&store, 30, None, false);
    let original = points(&path);
    let (_, key, value) = original
        .iter()
        .find(|(_, key, _)| key.starts_with(PREFIX))
        .unwrap();
    let initial = head(&store);
    let ordinary = {
        let mut group = open_consumer(&store, &initial, lineage(30)).unwrap();
        compartment_global(&mut group, 1)
            .unwrap()
            .unwrap()
            .to_bytes()
    };
    assert_ne!(value, &ordinary);
    drop(store);

    let db = rusqlite::Connection::open(&path).unwrap();
    let replace = |replacement: &[u8]| {
        assert_eq!(
            db.execute(
                "UPDATE pigiron_record SET value = ?1 WHERE space = ?2 AND key = ?3",
                rusqlite::params![replacement, Space::Execution as u8, key],
            )
            .unwrap(),
            1
        );
    };
    for replacement in [&[1; 7][..], &[1; 9], &[0; 8], &ordinary] {
        replace(replacement);
        let store = SqliteStore::open(&path).unwrap();
        let mut group = open_consumer(&store, &initial, lineage(30)).unwrap();
        assert_eq!(
            run_delivery(&mut group, 1, MEASURED, LIMIT)
                .unwrap_err()
                .kind,
            StoreErrorKind::Corrupt
        );
        drop(group);
        assert_eq!(head(&store), initial);
        assert_eq!(store.batch(&initial, "hit").unwrap(), None);
    }
    replace(value);
    assert_eq!(points(&path), original);
    let store = SqliteStore::open(&path).unwrap();
    let mut group = open_consumer(&store, &initial, lineage(30)).unwrap();
    run(&mut group, MEASURED, LIMIT);
    publish(group, "hit");
    batch(&store, "hit", &[1]);
}

#[test]
fn each_short_miss_and_failed_site_write_rolls_back_a_caught_tag_delivery() {
    let warm = cold::Fixture::new();
    let control = SqliteStore::open(warm.path()).unwrap();
    setup(&control, 30);
    let mut group = open_consumer(&control, &head(&control), lineage(30)).unwrap();
    let exact = run(&mut group, CAUGHT, LIMIT);
    publish(group, "caught");
    batch(&control, "caught", &[26, 27]);

    let fixture = cold::Fixture::new();
    let path = fixture.path();
    let store = SqliteStore::open(&path).unwrap();
    setup(&store, 30);
    let before = head(&store);
    let original = points(&path);
    let mut group = open_consumer(&store, &before, lineage(30)).unwrap();
    for fuel in 0..exact {
        assert!(
            matches!(
                run_delivery(&mut group, 1, CAUGHT, fuel).unwrap(),
                DeliveryProgress::FuelExhausted { .. }
            ),
            "budget {fuel} of {exact}"
        );
    }
    group.discard().unwrap();
    assert_eq!(head(&store), before);
    assert_eq!(points(&path), original);
    assert_eq!(store.batch(&before, "caught").unwrap(), None);

    let db = rusqlite::Connection::open(&path).unwrap();
    let key_hex: String = PREFIX.iter().map(|byte| format!("{byte:02x}")).collect();
    db.execute_batch(&format!(
        "CREATE TRIGGER reject_template_point BEFORE INSERT ON pigiron_record
         WHEN NEW.space = {space} AND substr(NEW.key, 1, 21) = X'{key_hex}'
         BEGIN SELECT RAISE(ABORT, 'injected template site failure'); END",
        space = Space::Execution as u8,
    ))
    .unwrap();
    let mut group = open_consumer(&store, &before, lineage(30)).unwrap();
    match run_delivery(&mut group, 1, CAUGHT, exact) {
        Err(error) => assert!(
            error.to_string().contains("injected template site failure"),
            "{error}"
        ),
        Ok(DeliveryProgress::Quiescent { .. }) => assert!(matches!(
            group.commit(
                NextHead {
                    revision: "caught".into(),
                    format_version: FORMAT.into(),
                    consumer: Vec::new(),
                },
                &[]
            ),
            Publication::Failed(error) if error.to_string().contains("injected template site failure")
        )),
        result => panic!("{result:?}"),
    }
    assert_eq!(head(&store), before);
    assert_eq!(points(&path), original);
    assert_eq!(store.batch(&before, "caught").unwrap(), None);
    db.execute_batch("DROP TRIGGER reject_template_point")
        .unwrap();
    drop(db);
    drop(store);

    let store = SqliteStore::open(&path).unwrap();
    let mut group = open_consumer(&store, &before, lineage(30)).unwrap();
    assert_eq!(run(&mut group, CAUGHT, exact), exact);
    publish(group, "caught");
    batch(&store, "caught", &[26, 27]);
    assert_eq!(head(&store), head(&control));
    assert_eq!(points(&path), points(&warm.path()));

    let committed_sites = sites(&path);
    assert_eq!(committed_sites.len(), 1);
    let mut group = open_consumer(&store, &head(&store), lineage(30)).unwrap();
    run(&mut group, CAUGHT, LIMIT);
    publish(group, "again");
    batch(&store, "again", &[26, 27]);
    assert_eq!(sites(&path), committed_sites);
}

#[test]
fn cold_resume_rejects_a_non_string_in_a_verified_template_operand() {
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    let store = SqliteStore::open(&path).unwrap();
    setup(&store, 30);
    measure(&store, 30, None, false);
    suspend(&store, 30);
    let before = head(&store);
    let original = points(&path);
    let leading_text = encode_value(&Value::String(vec![u16::from(b'U')]));
    let target = original
        .iter()
        .filter(|(space, key, value)| {
            *space == Space::Execution as u8
                && key.starts_with(b"script-async-value/")
                && key.ends_with(&2_u32.to_be_bytes())
                && *value == leading_text
        })
        .collect::<Vec<_>>();
    assert_eq!(target.len(), 1);
    let key = &target[0].1;
    drop(store);

    let db = rusqlite::Connection::open(&path).unwrap();
    let replace = |value: &[u8]| {
        assert_eq!(
            db.execute(
                "UPDATE pigiron_record SET value = ?1 WHERE space = ?2 AND key = ?3",
                rusqlite::params![value, Space::Execution as u8, key],
            )
            .unwrap(),
            1
        );
    };
    replace(&encode_value(&Value::Bool(false)));
    let corrupted = points(&path);
    let store = SqliteStore::open(&path).unwrap();
    let mut group = open_consumer(&store, &before, lineage(30)).unwrap();
    let error = run_delivery(&mut group, 1, COMPLETE, LIMIT).unwrap_err();
    assert_eq!(error.kind, StoreErrorKind::Corrupt, "{error}");
    drop(group);
    assert_eq!(head(&store), before);
    assert_eq!(store.batch(&before, "resumed").unwrap(), None);
    assert_eq!(points(&path), corrupted);

    replace(&leading_text);
    assert_eq!(points(&path), original);
    drop(db);
    resume(&store, 30, "next", None);
}
