#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v5 as v5;
use pigiron_intrinsic_manifest_v6 as v6;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use v6::{Dispatch, GlobalValue, Id, Key, OwnProperty, Property, Value};

const NAMES: &str = "Object.getOwnPropertyNames";
const SYMBOLS: &str = "Object.getOwnPropertySymbols";
const METHODS: [(&str, &str); 2] = [
    ("getOwnPropertyNames", NAMES),
    ("getOwnPropertySymbols", SYMBOLS),
];
const OBJECT_KEYS: [&str; 15] = [
    "length",
    "name",
    "prototype",
    "create",
    "defineProperty",
    "freeze",
    "getOwnPropertyDescriptor",
    "getOwnPropertyNames",
    "getOwnPropertySymbols",
    "getPrototypeOf",
    "isExtensible",
    "isFrozen",
    "keys",
    "preventExtensions",
    "setPrototypeOf",
];

fn verdict(satisfied: bool) -> Result<(), &'static str> {
    if satisfied {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

fn id(name: &str) -> Result<Id, &'static str> {
    v6::intrinsic(name).ok_or("specgraph assertion")
}

fn lift_value(value: v5::Value) -> Value {
    match value {
        v5::Value::Undefined => Value::Undefined,
        v5::Value::NumberBits(bits) => Value::NumberBits(bits),
        v5::Value::String(text) => Value::String(text),
        v5::Value::Object(old) => Value::Object(Id::from_v5(old)),
        v5::Value::Symbol(symbol) => Value::Symbol(symbol),
    }
}

fn lift_descriptor(row: &v5::OwnProperty) -> OwnProperty {
    let property = match row.property {
        v5::Property::Data { value, writable } => Property::Data {
            value: lift_value(value),
            writable,
        },
        v5::Property::Accessor { get, set } => Property::Accessor {
            get: get.map(Id::from_v5),
            set: set.map(Id::from_v5),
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
    v6::intrinsic(edge.name()).is_some_and(|resolved| {
        resolved == edge && hash(resolved) == hash(edge) && v6::objects().contains(&edge)
    })
}

fn value_is_closed(value: Value) -> bool {
    match value {
        Value::Object(edge) => canonical(edge),
        Value::Symbol(symbol) => v6::symbols().contains(&symbol),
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

// check: INTRINSIC-V6-ID-1
#[test]
fn exact_identity_merge_and_bridge() -> Result<(), &'static str> {
    let mut expected: Vec<_> = v5::objects().iter().map(|old| old.name()).collect();
    expected.extend([NAMES, SYMBOLS]);
    expected.sort_unstable_by_key(|name| name.as_bytes());
    verdict(v6::PROFILE == "locked-realm-bootstrap-v6")?;
    verdict(
        v6::objects()
            .iter()
            .map(|current| current.name())
            .eq(expected),
    )?;
    for &current in v6::objects() {
        verdict(v6::intrinsic(current.name()) == Some(current))?;
        verdict(current.as_v5() == v5::intrinsic(current.name()))?;
    }
    for &old in v5::objects() {
        let current = Id::from_v5(old);
        verdict(current.name() == old.name())?;
        verdict(v6::intrinsic(old.name()) == Some(current))?;
        verdict(current.as_v5() == Some(old))?;
    }
    verdict(id(NAMES)? != id(SYMBOLS)?)?;
    for (_, name) in METHODS {
        let current = id(name)?;
        verdict(current.name() == name && current.as_v5().is_none())?;
        verdict(v5::intrinsic(name).is_none())?;
    }
    Ok(())
}

// check: INTRINSIC-V6-ID-1
#[test]
fn intrinsic_query_requires_exact_bytes() -> Result<(), &'static str> {
    for invalid in [
        "",
        "object.getOwnPropertyNames",
        "Object.getOwnPropertyNames\0",
        "\u{feff}Object.getOwnPropertyNames",
    ] {
        verdict(v6::intrinsic(invalid).is_none())?;
    }
    let mut names: Vec<_> = v5::objects().iter().map(|old| old.name()).collect();
    names.extend([NAMES, SYMBOLS]);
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
            if !names.contains(&invalid.as_str()) {
                verdict(v6::intrinsic(&invalid).is_none())?;
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-V6-SHAPE-1, INTRINSIC-V6-CLOSED-1, INTRINSIC-V6-GLOBALS-1
#[test]
fn object_has_the_ordered_canonical_descriptors() -> Result<(), &'static str> {
    let object_id = id("Object")?;
    let old_id = v5::intrinsic("Object").ok_or("v5 Object missing")?;
    let old = v5::object(old_id);
    let object = v6::object(object_id);
    verdict(
        object
            .own
            .iter()
            .map(|row| row.key)
            .eq(OBJECT_KEYS.map(Key::String)),
    )?;
    let expected_additions = [
        frozen_data(Key::String(METHODS[0].0), Value::Object(id(NAMES)?)),
        frozen_data(Key::String(METHODS[1].0), Value::Object(id(SYMBOLS)?)),
    ];
    verdict(object.own[7..9] == expected_additions)?;
    verdict(
        object.own[..7]
            .iter()
            .chain(&object.own[9..])
            .copied()
            .eq(old.own.iter().map(lift_descriptor)),
    )?;
    for row in object.own {
        if let Key::String(key) = row.key {
            verdict(
                v6::own_string(object_id, &key.encode_utf16().collect::<Vec<_>>()) == Some(row),
            )?;
        }
    }
    for &symbol in v5::symbols() {
        verdict(v6::own_symbol(object_id, symbol).is_none())?;
    }
    Ok(())
}

// check: INTRINSIC-V6-SHAPE-1, INTRINSIC-V6-CLOSED-1
#[test]
fn added_methods_are_distinct_frozen_nonconstructors() -> Result<(), &'static str> {
    let function_prototype = id("Function.prototype")?;
    let tag = v5::symbols()
        .iter()
        .copied()
        .find(|symbol| symbol.name() == "toStringTag")
        .ok_or("v5 Symbol.toStringTag missing")?;
    for (name, full_name) in METHODS {
        let method = id(full_name)?;
        let object = v6::object(method);
        let expected = [
            frozen_data(
                Key::String("length"),
                Value::NumberBits(0x3ff0_0000_0000_0000),
            ),
            frozen_data(Key::String("name"), Value::String(name)),
        ];
        verdict(object.prototype == Some(function_prototype))?;
        verdict(object.call == Dispatch::Native && object.construct == Dispatch::Absent)?;
        verdict(!object.extensible && object.own == expected)?;
        for (key, row) in [("length", &expected[0]), ("name", &expected[1])] {
            let words: Vec<_> = key.encode_utf16().collect();
            verdict(v6::own_string(method, &words) == Some(row))?;
        }
        for key in ["call", "prototype", "\u{feff}name"] {
            let words: Vec<_> = key.encode_utf16().collect();
            verdict(v6::own_string(method, &words).is_none())?;
        }
        verdict(v6::own_symbol(method, tag).is_none())?;
    }
    Ok(())
}

// check: INTRINSIC-V6-SHAPE-1, INTRINSIC-V6-CLOSED-1
#[test]
fn predecessor_rows_and_edges_lift_into_the_v6_view() -> Result<(), &'static str> {
    for &old in v5::objects() {
        let expected = v5::object(old);
        let lifted = v6::object(Id::from_v5(old));
        verdict(lifted.prototype == expected.prototype.map(Id::from_v5))?;
        verdict(lifted.call == expected.call && lifted.construct == expected.construct)?;
        verdict(lifted.extensible == expected.extensible)?;
        if old.name() != "Object" {
            verdict(
                lifted
                    .own
                    .iter()
                    .copied()
                    .eq(expected.own.iter().map(lift_descriptor)),
            )?;
        }
    }

    for &current in v6::objects() {
        let object = v6::object(current);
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

// check: INTRINSIC-V6-SHAPE-1
#[test]
fn lookup_is_exact_for_utf16_words_and_symbol_identity() -> Result<(), &'static str> {
    let mut state = 0x5ada_9715;
    for &current in v6::objects() {
        let own = v6::object(current).own;
        let check_string = |key: &[u16]| {
            let expected = own
                .iter()
                .find(|row| matches!(row.key, Key::String(name) if exact_utf16(name, key)));
            verdict(v6::own_string(current, key) == expected)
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
        for &symbol in v5::symbols() {
            let expected = own.iter().find(|row| row.key == Key::Symbol(symbol));
            verdict(v6::own_symbol(current, symbol) == expected)?;
        }
        if let Some(prototype) = v6::object(current).prototype {
            for inherited in v6::object(prototype).own {
                if let Key::String(name) = inherited.key {
                    check_string(&name.encode_utf16().collect::<Vec<_>>())?;
                }
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-V6-GLOBALS-1, INTRINSIC-V6-CLOSED-1
#[test]
fn global_recipes_protected_names_and_well_known_symbols_match_v5() -> Result<(), &'static str> {
    verdict(v6::symbols() == v5::symbols())?;
    for &symbol in v5::symbols() {
        let name = symbol.name();
        verdict(v6::symbol(name) == Some(symbol))?;
        for invalid in [format!("{name}\0"), format!(" {name}"), name.to_uppercase()] {
            verdict(v6::symbol(&invalid) == v5::symbol(&invalid))?;
        }
    }
    let old_globals = v5::initial_globals();
    let globals = v6::initial_globals();
    verdict(globals.len() == old_globals.len())?;
    for (old, current) in old_globals.iter().zip(globals) {
        let expected = match old.value {
            v5::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
            v5::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
            v5::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
        };
        verdict(current.name == old.name && current.value == expected)?;
        verdict(current.writable == old.writable)?;
        verdict(current.enumerable == old.enumerable)?;
        verdict(current.configurable == old.configurable)?;
        if current.name == "Object" {
            verdict(current.value == GlobalValue::Static(Value::Object(id("Object")?)))?;
        }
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
            verdict(v6::is_protected(&key) == v5::is_protected(&key))?;
        }
    }
    for name in [
        "",
        METHODS[0].0,
        METHODS[1].0,
        NAMES,
        SYMBOLS,
        "Object",
        "Function",
        "NaN",
        "undefined",
        "eval",
    ] {
        let key: Vec<_> = name.encode_utf16().collect();
        verdict(v6::is_protected(&key) == v5::is_protected(&key))?;
    }
    let mut state = 0xbe65_3041;
    for _ in 0..128 {
        let size = next_word(&mut state) % 24;
        let key: Vec<_> = (0..size).map(|_| next_word(&mut state)).collect();
        verdict(v6::is_protected(&key) == v5::is_protected(&key))?;
    }
    Ok(())
}

const WASI_PROBE: &str = r#"
#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v6 as manifest;
use std::hint::black_box;

fn main() {
    let object = manifest::intrinsic(black_box("Object")).unwrap();
    for (key, name) in [
        ("getOwnPropertyNames", "Object.getOwnPropertyNames"),
        ("getOwnPropertySymbols", "Object.getOwnPropertySymbols"),
    ] {
        let method = manifest::intrinsic(black_box(name)).unwrap();
        let words: Vec<u16> = black_box(key).encode_utf16().collect();
        assert!(matches!(
            manifest::own_string(object, &words).unwrap().property,
            manifest::Property::Data { value: manifest::Value::Object(edge), .. }
                if edge == method
        ));
        assert_eq!(manifest::object(method).call, manifest::Dispatch::Native);
    }
    let tag = manifest::symbol(black_box("toStringTag")).unwrap();
    assert!(manifest::own_symbol(object, tag).is_none());
    assert!(manifest::objects().contains(&object));
    assert!(!manifest::symbols().is_empty());
    assert!(!manifest::initial_globals().is_empty());
    black_box(manifest::is_protected(black_box(&[79, 98, 106, 101, 99, 116])));
}
"#;

struct Scratch(std::path::PathBuf);

impl Scratch {
    fn create() -> Result<Self, &'static str> {
        let base = std::env::temp_dir();
        for attempt in 0..32 {
            let path = base.join(format!("pigiron-v6-wasi-{}-{attempt}", std::process::id()));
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

// check: INTRINSIC-V6-HOST-1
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
             [dependencies]\npigiron-intrinsic-manifest-v6 = {{ path = {:?} }}\n",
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
