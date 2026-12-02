use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup},
    vm::{create_promise_methods_compartment, run_delivery, DeliveryProgress, Endowment},
};

const OUT: &str = "function out(x) { emit(new Uint8Array([x])); }";
const BUDGET: u64 = 30_000;

fn provision(group: &mut impl StoreGroup, sources: &[&str]) {
    let profile = ScriptProfile::PromiseMethods;
    create_promise_methods_compartment(
        group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 7,
        }],
    )
    .unwrap();
    for source in std::iter::once(OUT).chain(sources.iter().copied()) {
        let artifact = compile_artifact_for_profile(source, profile)
            .unwrap_or_else(|error| panic!("compile {source}: {error:?}"));
        install_for_profile(group, 1, &artifact, profile).unwrap();
    }
    execute(group, OUT, BUDGET);
}

fn execute(group: &mut impl StoreGroup, source: &str, budget: u64) -> u64 {
    match run_delivery(group, 1, source, budget).unwrap() {
        DeliveryProgress::Quiescent { fuel } => fuel.consumed,
        progress => panic!("run {source}: {progress:?}"),
    }
}

fn publish(group: impl StoreGroup, revision: &str) {
    let result = group.commit(
        NextHead {
            revision: revision.into(),
            format_version: "10".into(),
            consumer: vec![],
        },
        &[],
    );
    assert!(matches!(result, Publication::Committed(_)), "{result:?}");
}

fn assert_output(store: &impl Store, revision: &str, expected: &[u8]) {
    let head = store.snapshot().unwrap().unwrap();
    let output = store.batch(&head, revision).unwrap().unwrap_or_default();
    let bytes: Vec<_> = output
        .into_iter()
        .flat_map(|record| {
            assert_eq!(record.tag, 7);
            assert_eq!(record.payload.len(), 1);
            record.payload
        })
        .collect();
    assert_eq!(bytes, expected);
}

#[test]
fn catch_and_finally_invoke_the_receiver_then_after_the_required_lookups() {
    let source = "
        let C = Promise.prototype.catch;
        let F = Promise.prototype.finally;
        let marker = {};
        let d = Object.getOwnPropertyDescriptor(Promise.prototype, 'catch');
        let f = Object.getOwnPropertyDescriptor(Promise.prototype, 'finally');
        out(d.value === C && f.value === F && C !== F && C.length === 1 &&
            F.length === 1 && C.name === 'catch' && F.name === 'finally' &&
            !d.writable && !d.enumerable && !d.configurable &&
            !f.writable && !f.enumerable && !f.configurable ? 1 : 99);
        let inherited = {};
        let receiver = Object.create(inherited);
        Object.defineProperty(inherited, 'then', {get: function () {
            out(this === receiver ? 2 : 99);
            return function (first, second) {
                out(this === receiver && arguments.length === 2 && second === marker ?
                    (first === undefined ? 3 : (first === marker ? 6 : 99)) : 99);
                return marker;
            };
        }});
        let c = {};
        Object.defineProperty(c, Symbol.species, {get: function () {
            out(this === c ? 5 : 99);
            return null;
        }});
        Object.defineProperty(receiver, 'constructor', {get: function () {
            out(this === receiver ? 4 : 99);
            return c;
        }});
        out(C.call(receiver, marker, 99) === marker ? 7 : 99);
        out(F.call(receiver, marker, 99) === marker ? 8 : 99);
        try { F.call('primitive', marker); } catch (e) { out(e instanceof TypeError ? 9 : 99); }
        try { C.call(null, marker); } catch (e) { out(e instanceof TypeError ? 10 : 99); }
        try { C.call({then: 1}, marker); } catch (e) { out(e instanceof TypeError ? 11 : 99); }
        try { F.call({constructor: 1, then: function () { out(99); }}, marker); }
        catch (e) { out(e instanceof TypeError ? 12 : 99); }
        let poisoned = {};
        Object.defineProperty(poisoned, 'then', {get: function () { throw marker; }});
        try { C.call(poisoned, marker); } catch (e) { out(e === marker ? 13 : 99); }
        try { F.call(poisoned, marker); } catch (e) { out(e === marker ? 14 : 99); }
    ";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group, &[source]);
    execute(&mut group, source, BUDGET);
    publish(group, "invoke");
    assert_output(
        &store,
        "invoke",
        &[1, 2, 3, 7, 4, 5, 2, 6, 8, 9, 10, 11, 12, 13, 14],
    );
}

const SAVE: &str = "
    let value = {};
    let reason = {};
    let marker = {};
    let yes;
    let no;
    let returned;
    let thrown;
    let temporary;
    let cleanup = Promise.resolve();
    Object.defineProperty(cleanup, 'then', {value: function (continuation) {
        out(this === cleanup && arguments.length === 1 ? 1 : 99);
        temporary = continuation;
        return marker;
    }});
    function onFinally(formal) {
        out(this === undefined && arguments.length === 0 && formal === undefined ? 2 : 99);
        return cleanup;
    }
    let receiver = {then: function (fulfill, reject) {
        yes = fulfill;
        no = reject;
        return marker;
    }};
    let result = Promise.prototype.finally.call(receiver, onFinally);
    let alias = yes;
    let props = Reflect.ownKeys(yes);
    let length = Object.getOwnPropertyDescriptor(yes, 'length');
    out(result === marker && yes !== no && props.length === 2 &&
        props[0] === 'length' && props[1] === 'name' && yes.name === '' &&
        length.value === 1 && length.configurable && !length.enumerable &&
        !length.writable && Object.isExtensible(yes) &&
        Object.getPrototypeOf(yes) === Object.getPrototypeOf(Promise.prototype.then) ? 3 : 99);
    out(yes.call(receiver, value, 99) === marker ? 4 : 99);
    returned = temporary;
    out(no.call(receiver, reason, 99) === marker ? 5 : 99);
    thrown = temporary;
    temporary = undefined;
    let returnedAlias = returned;
    let thrownAlias = thrown;
";

const VERIFY: &str = "
    out(alias === yes && returned === returnedAlias && thrown === thrownAlias &&
        returned !== thrown && returned.length === 0 && thrown.name === '' ? 6 : 99);
    out(returned.call(reason, 99) === value ? 7 : 99);
    try { thrown.call(value); } catch (e) { out(e === reason ? 8 : 99); }
    try { new yes(); } catch (e) { out(e instanceof TypeError ? 9 : 99); }
    try { new returned(); } catch (e) { out(e instanceof TypeError ? 10 : 99); }
    alias();
    out(temporary !== returned && temporary() === undefined ? 11 : 99);
";

fn save(store: &impl Store) {
    let mut group = store.begin(None).unwrap();
    provision(&mut group, &[SAVE, VERIFY]);
    execute(&mut group, SAVE, BUDGET);
    publish(group, "save");
    assert_output(store, "save", &[3, 2, 1, 4, 2, 1, 5]);
}

fn verify(store: &impl Store, budget: u64) -> u64 {
    let mut group = store.begin(Some("save")).unwrap();
    let consumed = execute(&mut group, VERIFY, budget);
    publish(group, "verify");
    assert_output(store, "verify", &[6, 7, 8, 9, 10, 2, 1, 11]);
    consumed
}

#[test]
fn saved_wrappers_recreate_continuations_and_preserve_the_original_argument() {
    let store = MemoryStore::new();
    save(&store);
    let budget = verify(&store, BUDGET);
    let retried = MemoryStore::new();
    save(&retried);
    let mut group = retried.begin(Some("save")).unwrap();
    assert!(matches!(
        run_delivery(&mut group, 1, VERIFY, budget - 1).unwrap(),
        DeliveryProgress::FuelExhausted { .. }
    ));
    drop(group);
    assert_eq!(verify(&retried, budget), budget);
}

const SUSPEND: &str = "
    let release;
    let gate = new Promise(function (resolve) { release = resolve; });
    let marker = {};
    let original = {};
    let yes, no, saved;
    let cleanup = Promise.resolve();
    Object.defineProperty(cleanup, 'then', {value: function (continuation) {
        saved = continuation;
        return marker;
    }});
    let receiver = {then: function (fulfill, reject) { yes = fulfill; no = reject; }};
    Promise.prototype.finally.call(receiver, function () { return cleanup; });
    async function retain(wrapper, reject) {
        wrapper(original);
        let continuation = saved;
        saved = undefined;
        await gate;
        out(wrapper(original) === marker ? (reject ? 4 : 2) : 99);
        saved = undefined;
        if (reject) {
            try { continuation(); } catch (e) { out(e === original ? 5 : 99); }
        } else {
            out(continuation() === original ? 3 : 99);
        }
    }
    retain(yes, false);
    retain(no, true);
    yes = undefined;
    no = undefined;
    out(1);
";

const RESUME: &str = "release(0);";

fn suspend(store: &impl Store) {
    let mut group = store.begin(None).unwrap();
    provision(&mut group, &[SUSPEND, RESUME]);
    execute(&mut group, SUSPEND, BUDGET);
    publish(group, "suspended");
    assert_output(store, "suspended", &[1]);
}

fn resume(store: &impl Store, budget: u64) -> u64 {
    let mut group = store.begin(Some("suspended")).unwrap();
    let consumed = execute(&mut group, RESUME, budget);
    publish(group, "resumed");
    assert_output(store, "resumed", &[2, 3, 4, 5]);
    consumed
}

#[test]
fn suspended_frames_restore_each_wrapper_and_continuation_from_their_locals() {
    let store = MemoryStore::new();
    suspend(&store);
    resume(&store, BUDGET);
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[test]
fn sqlite_reopen_of_suspended_finally_functions_matches_memory_fuel() {
    use pigiron::sqlite::SqliteStore;
    use std::{env, fs, time::SystemTime};

    let memory = MemoryStore::new();
    suspend(&memory);
    let budget = resume(&memory, BUDGET);

    let unique = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory =
        env::temp_dir().join(format!("pigiron-finally-{}-{unique}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    struct Fixture(std::path::PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let fixture = Fixture(directory);
    let path = fixture.0.join("checkpoint.sqlite");
    suspend(&SqliteStore::open(&path).unwrap());
    let reopened = SqliteStore::open(&path).unwrap();
    let mut group = reopened.begin(Some("suspended")).unwrap();
    assert!(matches!(
        run_delivery(&mut group, 1, RESUME, budget - 1).unwrap(),
        DeliveryProgress::FuelExhausted { .. }
    ));
    drop(group);
    drop(reopened);
    assert_eq!(resume(&SqliteStore::open(&path).unwrap(), budget), budget);
}

#[test]
fn callable_finally_adds_two_capture_and_two_allocation_credits_before_invoke() {
    const RUN: &str = "
        try { Promise.prototype.finally.call(receiver, callback); }
        catch (error) { out(error === marker ? 1 : 99); }
    ";
    fn cost(callback: &str) -> u64 {
        let setup = format!(
            "
            let marker = {{}};
            let receiver = {{constructor: undefined, then: function () {{ throw marker; }}}};
            let callback = {callback};
        "
        );
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        provision(&mut group, &[&setup, RUN]);
        execute(&mut group, &setup, BUDGET);
        let consumed = execute(&mut group, RUN, BUDGET);
        publish(group, "cost");
        assert_output(&store, "cost", &[1]);
        consumed
    }
    assert_eq!(cost("function () {}"), cost("undefined") + 4);
}

#[test]
fn wrappers_keep_the_initial_species_and_adopt_cleanup_through_its_capability() {
    let source = "
        let yes;
        let marker = {};
        let original = {};
        let resolved = {};
        let adopted;
        let settings = {};
        function Species(executor) {
            executor(function (value) { adopted = value; }, function () { out(99); });
            return resolved;
        }
        Object.defineProperty(Species, 'resolve', {get: function () { out(99); throw marker; }});
        Object.defineProperty(resolved, 'then', {value: function (continuation) {
            out(this === resolved && arguments.length === 1 &&
                continuation() === original ? 2 : 99);
            return marker;
        }});
        Object.defineProperty(settings, Symbol.species, {get: function () {
            out(1);
            return Species;
        }, configurable: true});
        let receiver = {constructor: settings, then: function (fulfill) {
            yes = fulfill;
            Object.defineProperty(settings, Symbol.species, {value: 17});
        }};
        Promise.prototype.finally.call(receiver, function () { return original; });
        out(yes(original) === marker && adopted === original ? 3 : 99);
        let reason = {};
        let shouldThrow = false;
        let second = {then: function (fulfill) { yes = fulfill; }};
        Promise.prototype.finally.call(second, function () {
            if (shouldThrow) throw reason;
            let p = Promise.resolve(0);
            Object.defineProperty(p, 'constructor', {get: function () { throw marker; }});
            return p;
        });
        try { yes(original); } catch (error) { out(error === marker ? 4 : 99); }
        shouldThrow = true;
        try { yes(original); } catch (error) { out(error === reason ? 5 : 99); }
    ";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group, &[source]);
    execute(&mut group, source, BUDGET);
    publish(group, "species");
    assert_output(&store, "species", &[1, 2, 3, 4, 5]);
}

#[test]
fn pending_cleanup_thenables_preserve_or_replace_the_original_completion() {
    let setup = "
        let releases = [];
        let marker = {};
        function cleanup() {
            return {then: function (yes, no) {
                releases[releases.length] = function (fulfilled) {
                    if (fulfilled) yes(99);
                    else no(marker);
                };
            }};
        }
        Promise.resolve(11).finally(cleanup).then(out, function () { out(99); });
        Promise.reject(12).finally(cleanup).then(function () { out(99); }, out);
        Promise.resolve(13).finally(cleanup).then(function () { out(99); },
            function (reason) { out(reason === marker ? 13 : 99); });
        Promise.reject(14).finally(cleanup).then(function () { out(99); },
            function (reason) { out(reason === marker ? 14 : 99); });
    ";
    let settle =
        "releases[0](true); releases[1](true); releases[2](false); releases[3](false); out(1);";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group, &[setup, settle]);
    execute(&mut group, setup, BUDGET);
    publish(group, "cleanup");
    assert_output(&store, "cleanup", &[]);
    let mut group = store.begin(Some("cleanup")).unwrap();
    execute(&mut group, settle, BUDGET);
    publish(group, "settled");
    assert_output(&store, "settled", &[1, 11, 12, 13, 14]);
}
