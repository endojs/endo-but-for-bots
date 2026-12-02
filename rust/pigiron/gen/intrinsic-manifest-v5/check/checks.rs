#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v4 as v4;
use pigiron_intrinsic_manifest_v5 as v5;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use v5::{Dispatch, GlobalValue, Id, Key, OwnProperty, Property, Value};

const CATCH: &str = "Promise.prototype.catch";
const FINALLY: &str = "Promise.prototype.finally";

fn verdict(satisfied: bool) -> Result<(), &'static str> {
    if satisfied {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

fn id(name: &str) -> Result<Id, &'static str> {
    v5::intrinsic(name).ok_or("specgraph assertion")
}

fn lift_value(value: v4::Value) -> Value {
    match value {
        v4::Value::Undefined => Value::Undefined,
        v4::Value::NumberBits(bits) => Value::NumberBits(bits),
        v4::Value::String(text) => Value::String(text),
        v4::Value::Object(old) => Value::Object(Id::from_v4(old)),
        v4::Value::Symbol(symbol) => Value::Symbol(symbol),
    }
}

fn lift_descriptor(row: &v4::OwnProperty) -> OwnProperty {
    let property = match row.property {
        v4::Property::Data { value, writable } => Property::Data {
            value: lift_value(value),
            writable,
        },
        v4::Property::Accessor { get, set } => Property::Accessor {
            get: get.map(Id::from_v4),
            set: set.map(Id::from_v4),
        },
    };
    OwnProperty {
        key: row.key,
        enumerable: row.enumerable,
        configurable: row.configurable,
        property,
    }
}

fn frozen_data(key: Key, value: Value) -> OwnProperty {
    OwnProperty {
        key,
        enumerable: false,
        configurable: false,
        property: Property::Data {
            value,
            writable: false,
        },
    }
}

fn hash(id: Id) -> u64 {
    let mut hasher = DefaultHasher::new();
    id.hash(&mut hasher);
    hasher.finish()
}

fn canonical(edge: Id) -> bool {
    v5::intrinsic(edge.name()).is_some_and(|resolved| {
        resolved == edge && hash(resolved) == hash(edge) && v5::objects().contains(&edge)
    })
}

fn value_is_closed(value: Value) -> bool {
    match value {
        Value::Object(edge) => canonical(edge),
        Value::Symbol(symbol) => v5::symbols().contains(&symbol),
        Value::Undefined | Value::NumberBits(_) | Value::String(_) => true,
    }
}

fn exact_utf16(name: &str, key: &[u16]) -> bool {
    name.encode_utf16().eq(key.iter().copied())
}

fn next_word(state: &mut u32) -> u16 {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    (*state >> 16) as u16
}

// check: INTRINSIC-V5-ID-1
#[test]
fn exact_identity_merge_and_bridge() -> Result<(), &'static str> {
    let mut expected: Vec<_> = v4::objects().iter().map(|old| old.name()).collect();
    expected.extend([CATCH, FINALLY]);
    expected.sort_unstable_by_key(|name| name.as_bytes());
    verdict(v5::PROFILE == "locked-realm-bootstrap-v5")?;
    verdict(
        v5::objects()
            .iter()
            .map(|current| current.name())
            .eq(expected),
    )?;
    for &old in v4::objects() {
        let current = Id::from_v4(old);
        verdict(current.name() == old.name())?;
        verdict(v5::intrinsic(old.name()) == Some(current))?;
        verdict(current.as_v4() == Some(old))?;
    }
    let catch = id(CATCH)?;
    let finally = id(FINALLY)?;
    verdict(catch != finally)?;
    for (name, current) in [(CATCH, catch), (FINALLY, finally)] {
        verdict(current.name() == name && current.as_v4().is_none())?;
        verdict(v4::intrinsic(name).is_none())?;
    }
    Ok(())
}

// check: INTRINSIC-V5-ID-1
#[test]
fn intrinsic_query_requires_exact_bytes() -> Result<(), &'static str> {
    verdict(v5::intrinsic("").is_none())?;
    let mut names: Vec<_> = v4::objects().iter().map(|old| old.name()).collect();
    names.extend([CATCH, FINALLY]);
    for &name in &names {
        let mut case = name.to_owned();
        case.make_ascii_lowercase();
        if case == name {
            case.make_ascii_uppercase();
        }
        for invalid in [
            case,
            format!("{}\0{}", &name[..1], &name[1..]),
            format!("{name}\0"),
            format!("\u{feff}{name}"),
            format!(" {name}"),
            format!("{name}\t"),
        ] {
            if !v5::objects()
                .iter()
                .any(|candidate| candidate.name() == invalid)
            {
                verdict(v5::intrinsic(&invalid).is_none())?;
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-V5-SHAPE-1, INTRINSIC-V5-CLOSED-1, INTRINSIC-V5-GLOBALS-1
#[test]
fn promise_prototype_has_the_ordered_canonical_descriptors() -> Result<(), &'static str> {
    let prototype = id("Promise.prototype")?;
    let old = v4::intrinsic("Promise.prototype").ok_or("v4 Promise.prototype missing")?;
    let inherited = v4::object(old);
    let old_row = |name| {
        inherited
            .own
            .iter()
            .find(|row| row.key == name)
            .map(lift_descriptor)
            .ok_or("v4 Promise.prototype descriptor missing")
    };
    let tag = v4::symbols()
        .iter()
        .copied()
        .find(|symbol| symbol.name() == "toStringTag")
        .ok_or("v4 Symbol.toStringTag missing")?;
    let expected = [
        frozen_data(Key::String("catch"), Value::Object(id(CATCH)?)),
        old_row(Key::String("constructor"))?,
        frozen_data(Key::String("finally"), Value::Object(id(FINALLY)?)),
        old_row(Key::String("then"))?,
        old_row(Key::Symbol(tag))?,
    ];
    let object = v5::object(prototype);
    verdict(object.own == expected)?;
    verdict(object.prototype == Some(id("Object.prototype")?))?;
    verdict(object.call == Dispatch::Absent && object.construct == Dispatch::Absent)?;
    verdict(!object.extensible)?;
    for row in &expected {
        let found = match row.key {
            Key::String(key) => v5::own_string(prototype, &key.encode_utf16().collect::<Vec<_>>()),
            Key::Symbol(key) => v5::own_symbol(prototype, key),
        };
        verdict(found == Some(row))?;
    }
    Ok(())
}

// check: INTRINSIC-V5-SHAPE-1, INTRINSIC-V5-CLOSED-1
#[test]
fn added_methods_are_distinct_frozen_nonconstructors() -> Result<(), &'static str> {
    let function_prototype = id("Function.prototype")?;
    let tag = v4::symbols()
        .iter()
        .copied()
        .find(|symbol| symbol.name() == "toStringTag")
        .ok_or("v4 Symbol.toStringTag missing")?;
    for (full_name, name) in [(CATCH, "catch"), (FINALLY, "finally")] {
        let method = id(full_name)?;
        let object = v5::object(method);
        let expected = [
            frozen_data(Key::String("length"), Value::NumberBits(1.0_f64.to_bits())),
            frozen_data(Key::String("name"), Value::String(name)),
        ];
        verdict(object.prototype == Some(function_prototype))?;
        verdict(object.call == Dispatch::Native && object.construct == Dispatch::Absent)?;
        verdict(!object.extensible && object.own == expected)?;
        for (key, row) in [("length", &expected[0]), ("name", &expected[1])] {
            let words: Vec<_> = key.encode_utf16().collect();
            verdict(v5::own_string(method, &words) == Some(row))?;
        }
        for key in ["call", "prototype"] {
            let words: Vec<_> = key.encode_utf16().collect();
            verdict(v5::own_string(method, &words).is_none())?;
        }
        verdict(v5::own_symbol(method, tag).is_none())?;
    }
    Ok(())
}

// check: INTRINSIC-V5-SHAPE-1, INTRINSIC-V5-CLOSED-1
#[test]
fn predecessor_rows_and_edges_lift_into_the_v5_view() -> Result<(), &'static str> {
    for &old in v4::objects() {
        let expected = v4::object(old);
        let lifted = v5::object(Id::from_v4(old));
        verdict(lifted.prototype == expected.prototype.map(Id::from_v4))?;
        verdict(lifted.call == expected.call && lifted.construct == expected.construct)?;
        verdict(lifted.extensible == expected.extensible)?;
        if old.name() != "Promise.prototype" {
            verdict(
                lifted
                    .own
                    .iter()
                    .copied()
                    .eq(expected.own.iter().map(lift_descriptor)),
            )?;
        }
    }

    for &current in v5::objects() {
        let object = v5::object(current);
        verdict(canonical(current) && object.prototype.is_none_or(canonical))?;
        verdict(!object.extensible)?;
        for row in object.own {
            verdict(!row.enumerable && !row.configurable)?;
            match row.property {
                Property::Data { value, writable } => verdict(!writable && value_is_closed(value))?,
                Property::Accessor { get, set } => {
                    verdict(get.is_none_or(canonical) && set.is_none_or(canonical))?;
                }
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-V5-SHAPE-1
#[test]
fn lookup_is_exact_for_utf16_words_and_symbol_identity() -> Result<(), &'static str> {
    let mut state = 0x5ada_9715;
    for &current in v5::objects() {
        let own = v5::object(current).own;
        let check_string = |key: &[u16]| {
            let expected = own
                .iter()
                .find(|row| matches!(row.key, Key::String(name) if exact_utf16(name, key)));
            verdict(v5::own_string(current, key) == expected)
        };
        for key in [vec![], vec![0], vec![0xd800], vec![0xdc00], vec![0xfeff]] {
            check_string(&key)?;
        }
        for row in own {
            if let Key::String(name) = row.key {
                let original: Vec<_> = name.encode_utf16().collect();
                check_string(&original)?;
                for position in 0..original.len() {
                    let mut changed = original.clone();
                    changed[position] ^= 0x20;
                    check_string(&changed)?;
                    changed[position] = next_word(&mut state);
                    check_string(&changed)?;
                    changed[position] = original[position].wrapping_add(0x100);
                    check_string(&changed)?;
                }
                for extra in [0, 0x20, 0xd800, 0xdc00, 0xfeff] {
                    let mut changed = original.clone();
                    changed.push(extra);
                    check_string(&changed)?;
                    changed.rotate_right(1);
                    check_string(&changed)?;
                }
            }
        }
        for _ in 0..32 {
            let size = next_word(&mut state) % 24;
            let key: Vec<_> = (0..size).map(|_| next_word(&mut state)).collect();
            check_string(&key)?;
        }
        for &symbol in v4::symbols() {
            let expected = own.iter().find(|row| row.key == Key::Symbol(symbol));
            verdict(v5::own_symbol(current, symbol) == expected)?;
        }
        if let Some(prototype) = v5::object(current).prototype {
            for inherited in v5::object(prototype).own {
                if let Key::String(name) = inherited.key {
                    check_string(&name.encode_utf16().collect::<Vec<_>>())?;
                }
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-V5-GLOBALS-1, INTRINSIC-V5-CLOSED-1
#[test]
fn global_recipes_protected_names_and_well_known_symbols_match_v4() -> Result<(), &'static str> {
    verdict(v5::symbols() == v4::symbols())?;
    for &symbol in v4::symbols() {
        let name = symbol.name();
        verdict(v5::symbol(name) == Some(symbol))?;
        for invalid in [format!("{name}\0"), format!(" {name}"), name.to_uppercase()] {
            verdict(v5::symbol(&invalid) == v4::symbol(&invalid))?;
        }
    }
    let old_globals = v4::initial_globals();
    let globals = v5::initial_globals();
    verdict(globals.len() == old_globals.len())?;
    for (old, current) in old_globals.iter().zip(globals) {
        let expected = match old.value {
            v4::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
            v4::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
            v4::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
        };
        verdict(current.name == old.name && current.value == expected)?;
        verdict(current.writable == old.writable)?;
        verdict(current.enumerable == old.enumerable)?;
        verdict(current.configurable == old.configurable)?;
        if let GlobalValue::Static(value) = current.value {
            verdict(value_is_closed(value))?;
        }
        for name in [
            old.name.to_owned(),
            format!("{}\0", old.name),
            format!(" {}", old.name),
            format!("{} ", old.name),
            old.name.to_uppercase(),
        ] {
            let key: Vec<_> = name.encode_utf16().collect();
            verdict(v5::is_protected(&key) == v4::is_protected(&key))?;
        }
    }
    for name in [
        "",
        "catch",
        "finally",
        CATCH,
        FINALLY,
        "Promise",
        "NaN",
        "undefined",
        "eval",
    ] {
        let key: Vec<_> = name.encode_utf16().collect();
        verdict(v5::is_protected(&key) == v4::is_protected(&key))?;
    }
    let mut state = 0xbe65_3041;
    for _ in 0..128 {
        let size = next_word(&mut state) % 24;
        let key: Vec<_> = (0..size).map(|_| next_word(&mut state)).collect();
        verdict(v5::is_protected(&key) == v4::is_protected(&key))?;
    }
    Ok(())
}

const WASI_PROBE: &str = r#"
#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v5 as manifest;
use std::hint::black_box;

fn main() {
    let promise = manifest::intrinsic(black_box("Promise.prototype")).unwrap();
    for (key, name) in [
        ("catch", "Promise.prototype.catch"),
        ("finally", "Promise.prototype.finally"),
    ] {
        let method = manifest::intrinsic(black_box(name)).unwrap();
        let words: Vec<u16> = black_box(key).encode_utf16().collect();
        assert!(matches!(
            manifest::own_string(promise, &words).unwrap().property,
            manifest::Property::Data { value: manifest::Value::Object(edge), .. }
                if edge == method
        ));
        assert_eq!(manifest::object(method).call, manifest::Dispatch::Native);
    }
    let tag = manifest::symbol(black_box("toStringTag")).unwrap();
    assert!(manifest::own_symbol(promise, tag).is_some());
    assert!(manifest::objects().contains(&promise));
    assert!(!manifest::symbols().is_empty());
    assert!(!manifest::initial_globals().is_empty());
    black_box(manifest::is_protected(black_box(&[80, 114, 111, 109, 105, 115, 101])));
}
"#;

struct Scratch(std::path::PathBuf);

impl Scratch {
    fn create() -> Result<Self, &'static str> {
        let base = std::env::temp_dir();
        for attempt in 0..32 {
            let path = base.join(format!("pigiron-v5-wasi-{}-{attempt}", std::process::id()));
            match std::fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(_) => return Err("could not create WASI probe directory"),
            }
        }
        Err("could not allocate WASI probe directory")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// check: INTRINSIC-V5-HOST-1
#[test]
fn linked_wasi_metadata_probe_runs_without_entropy() -> Result<(), &'static str> {
    use std::process::Command;

    let scratch = Scratch::create()?;
    let path = &scratch.0;
    let unit = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    std::fs::write(
        path.join("Cargo.toml"),
        format!(
            "[package]\nname = \"manifest-probe\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\
             [[bin]]\nname = \"manifest-probe\"\npath = \"main.rs\"\n\
             [dependencies]\npigiron-intrinsic-manifest-v5 = {{ path = {:?} }}\n",
            unit.to_str().ok_or("manifest path is not UTF-8")?,
        ),
    )
    .map_err(|_| "could not write WASI probe manifest")?;
    std::fs::write(path.join("main.rs"), WASI_PROBE).map_err(|_| "could not write WASI probe")?;
    let cargo = std::path::Path::new(env!("CARGO"));
    let build = Command::new(cargo)
        .args(["build", "--offline", "--target", "wasm32-wasip1"])
        .current_dir(path)
        .env("CARGO_TARGET_DIR", path.join("target"))
        .env("RUSTC", cargo.with_file_name("rustc"))
        .output()
        .map_err(|_| "could not launch Cargo for WASI probe")?;
    if !build.status.success() {
        let _ = std::io::Write::write_all(&mut std::io::stderr(), &build.stderr);
        return Err("could not link WASI metadata probe");
    }

    let wasm = path.join("target/wasm32-wasip1/debug/manifest-probe.wasm");
    let host = Command::new("node")
        .args([
            "--no-warnings",
            "--input-type=module",
            "--eval",
            r#"
import { readFileSync } from 'node:fs';
import { WASI } from 'node:wasi';

const module = new WebAssembly.Module(readFileSync(process.argv[1]));
const imports = WebAssembly.Module.imports(module);
if (imports.some(({ module, name }) =>
    module === 'wasi_snapshot_preview1' && name === 'random_get')) {
  process.exit(42);
}
const wasi = new WASI({ version: 'preview1', returnOnExit: true });
const { wasi_snapshot_preview1: { random_get, ...allowed } } = wasi.getImportObject();
const instance = new WebAssembly.Instance(module, { wasi_snapshot_preview1: allowed });
process.exit(wasi.start(instance) === 0 ? 0 : 42);
"#,
        ])
        .arg(wasm)
        .output()
        .map_err(|_| "could not launch WebAssembly host")?;
    match host.status.code() {
        Some(0) => Ok(()),
        Some(42) => Err("specgraph assertion"),
        _ => {
            let _ = std::io::Write::write_all(&mut std::io::stderr(), &host.stderr);
            Err("WebAssembly host could not execute the metadata probe")
        }
    }
}
