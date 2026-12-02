#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{Change, MemoryStore, PointKey, Space, Store, StoreErrorKind, StoreGroup},
    vm::{create_bindings_compartment, evaluate, Evaluation},
};

fn install(group: &mut impl StoreGroup, source: &str) {
    let profile = ScriptProfile::Bindings;
    let artifact = compile_artifact_for_profile(source, profile)
        .unwrap_or_else(|error| panic!("compile {source}: {error:?}"));
    install_for_profile(group, 1, &artifact, profile).unwrap();
}

fn run(group: &mut impl StoreGroup, source: &str) -> Value {
    install(group, source);
    match evaluate(group, 1, source, 20_000).unwrap().1.unwrap() {
        Evaluation::Completed(value) => value,
        result => panic!("{source}: {result:?}"),
    }
}

#[test]
fn wrappers_have_utf16_slots_and_string_exotic_properties() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bindings_compartment(&mut group, 1, &[]).unwrap();
    assert_eq!(
        run(
            &mut group,
            r#"
            var input = '\uD83D\uDE00';
            var s = Object(input);
            var t = new Object(input);
            var u = new String(input);
            var length = Object.getOwnPropertyDescriptor(s, 'length');
            var index = Object.getOwnPropertyDescriptor(s, '0');
            Object.defineProperty(s, '0', { value: '\uD83D', writable: false });
            s['-0'] = 4;
            s['01'] = 5;
            s[3] = 6;
            s[Symbol.iterator] = 7;
            s.name = 8;
            var keys = Reflect.ownKeys(s);
            var enumerable = Object.keys(s);
            var writes = 0;
            try { s[0] = 'x'; } catch (e) { if (e instanceof TypeError) writes++; }
            try { delete s[1]; } catch (e) { if (e instanceof TypeError) writes++; }
            try { Object.defineProperty(s, 'length', { value: 1 }); }
            catch (e) { if (e instanceof TypeError) writes++; }
            try { new String(Symbol.iterator); }
            catch (e) { if (e instanceof TypeError) writes++; }
            try { String.prototype.valueOf.call(Object.create(String.prototype)); }
            catch (e) { if (e instanceof TypeError) writes++; }
            s !== t && t !== u && Object(s) === s && s instanceof String
                && Object.getPrototypeOf(s) === String.prototype
                && Object.prototype.toString.call(u) === '[object String]'
                && String.prototype.valueOf.call(s) === input
                && String.prototype.toString.call(t) === input
                && String.prototype.valueOf.call(String.prototype) === ''
                && (new String()).length === 0
                && (new String(undefined)).valueOf() === 'undefined'
                && String(Symbol.iterator) === 'Symbol(Symbol.iterator)'
                && input.length === 2 && input[0] === '\uD83D'
                && length.value === 2 && !length.enumerable
                && !length.writable && !length.configurable
                && index.value === '\uD83D' && index.enumerable
                && !index.writable && !index.configurable && writes === 5
                && keys.length === 8 && keys[0] === '0' && keys[1] === '1'
                && keys[2] === '3' && keys[3] === 'length' && keys[4] === '-0'
                && keys[5] === '01' && keys[6] === 'name' && keys[7] === Symbol.iterator
                && enumerable.length === 6 && enumerable[2] === '3'
                && enumerable[3] === '-0' && ('1' in s) && !('2' in s);
            "#,
        ),
        Value::Bool(true)
    );
}

#[test]
fn invalid_chunk_length_fails_before_guest_can_read_the_descriptor() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bindings_compartment(&mut group, 1, &[]).unwrap();
    let source = format!("var s = new String('{}\\uD800'); s;", "a".repeat(256));
    let Value::Object(object) = run(&mut group, &source) else {
        panic!("construction should produce a String object");
    };
    assert_eq!(run(&mut group, "s[256];"), Value::String(vec![0xd800]));
    let source = "s[256];";
    install(&mut group, source);
    group
        .stage_group(&[Change::Put(
            PointKey {
                space: Space::Heap,
                key: [&[16][..], &object.to_bytes(), &1_u32.to_be_bytes()].concat(),
            },
            vec![0xd8],
        )])
        .unwrap();
    let error = evaluate(&mut group, 1, source, 20_000).unwrap_err();
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[test]
fn sqlite_cold_reopen_retains_string_slot_identity_and_lone_surrogate() {
    use pigiron::{
        sqlite::SqliteStore,
        store::{NextHead, Publication, BINDINGS_FORMAT},
    };
    use std::{fs, path::PathBuf};

    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    let fixture =
        Fixture(std::env::temp_dir().join(format!("pigiron-string-object-{}", std::process::id())));
    fs::create_dir(&fixture.0).unwrap();
    let path = fixture.0.join("store.sqlite");
    let expected = {
        let store = SqliteStore::open(&path).unwrap();
        let mut group = store.begin(None).unwrap();
        create_bindings_compartment(&mut group, 1, &[]).unwrap();
        let boxed = run(
            &mut group,
            r"var boxed = new String('\uD800'); boxed.extra = 42; boxed;",
        );
        assert!(matches!(
            group.commit(
                NextHead {
                    revision: "boxed".to_string(),
                    format_version: BINDINGS_FORMAT.to_string(),
                    consumer: Vec::new(),
                },
                &[],
            ),
            Publication::Committed(_)
        ));
        boxed
    };

    let cold = SqliteStore::open(&path).unwrap();
    let mut group = cold.begin(Some("boxed")).unwrap();
    assert_eq!(run(&mut group, "boxed;"), expected);
    assert_eq!(
        run(&mut group, "String.prototype.valueOf.call(boxed);"),
        Value::String(vec![0xd800]),
    );
    assert_eq!(
        run(
            &mut group,
            r"boxed[0] === '\uD800' && boxed.length === 1 && boxed.extra === 42
                && boxed instanceof String;",
        ),
        Value::Bool(true)
    );
}
