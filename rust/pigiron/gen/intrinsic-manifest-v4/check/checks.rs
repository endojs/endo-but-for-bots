#![forbid(unsafe_code)]

use std::{
    collections::{BTreeSet, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    process::Command,
};

use pigiron_intrinsic_manifest_v3 as v3;
use pigiron_intrinsic_manifest_v4::{
    self as v4, Dispatch, Global, GlobalValue, Id, Key, OwnProperty, Property, Value,
};

const FACTORY: &str = "String.prototype[@@iterator]";
const PROTOTYPE: &str = "StringIteratorPrototype";
const NEXT: &str = "StringIteratorPrototype.next";
const ADDED_NAMES: [&str; 3] = [FACTORY, PROTOTYPE, NEXT];

fn verdict(satisfied: bool) -> Result<(), &'static str> {
    if satisfied {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

fn units(value: &str) -> Vec<u16> {
    value.encode_utf16().collect()
}

// check: INTRINSIC-V4-HOST-1
#[test]
fn wasm_metadata_consumer_has_no_wasi_random_get_import() -> Result<(), &'static str> {
    const CONSUMER: &str = r#"
use pigiron_intrinsic_manifest_v4 as manifest;
use std::hint::black_box;

fn main() {
    let name = black_box("String.prototype");
    let id = manifest::intrinsic(name).unwrap();
    let key = black_box([108, 101, 110, 103, 116, 104]); // length
    let symbol = manifest::symbol(black_box("iterator")).unwrap();
    black_box(manifest::objects());
    black_box(manifest::object(id));
    black_box(manifest::own_string(id, &key));
    black_box(manifest::own_symbol(id, symbol));
    black_box(manifest::symbols());
    black_box(manifest::initial_globals());
    black_box(manifest::is_protected(&key));
}
"#;
    const INSPECT_IMPORTS: &str = r#"
const { spawnSync } = require('node:child_process');
const { mkdtempSync, readFileSync, rmSync, writeFileSync } = require('node:fs');
const { tmpdir } = require('node:os');
const { join } = require('node:path');
const [cargo, manifestDir, source] = process.argv.slice(1);
const work = mkdtempSync(join(tmpdir(), 'pigiron-metadata-wasm-'));
try {
  writeFileSync(join(work, 'main.rs'), source);
  // A standalone workspace and a private target directory avoid nested Cargo locks.
  writeFileSync(join(work, 'Cargo.toml'), [
    '[workspace]',
    '[package]',
    'name = "metadata-probe"',
    'version = "0.0.0"',
    'edition = "2024"',
    '[[bin]]',
    'name = "metadata-probe"',
    'path = "main.rs"',
    '[dependencies]',
    'pigiron-intrinsic-manifest-v4 = { path = ' + JSON.stringify(manifestDir) + ' }',
  ].join('\n'));
  const targetDir = join(work, 'target');
  const env = { ...process.env };
  delete env.CARGO_MAKEFLAGS;
  delete env.MAKEFLAGS;
  delete env.MFLAGS;
  const built = spawnSync(cargo, [
    'build', '--offline', '--release', '--target', 'wasm32-wasip1',
    '--target-dir', targetDir,
  ], { cwd: work, env, timeout: 120_000, stdio: 'inherit' });
  if (built.error || built.status !== 0) {
    throw built.error ?? new Error('building the wasm32-wasip1 metadata consumer failed');
  }
  const wasm = readFileSync(join(targetDir, 'wasm32-wasip1', 'release', 'metadata-probe.wasm'));
  const imports = WebAssembly.Module.imports(new WebAssembly.Module(wasm));
  if (imports.some(({ module, name }) =>
    module === 'wasi_snapshot_preview1' && name === 'random_get')) {
    console.error('metadata consumer imports wasi_snapshot_preview1.random_get');
    process.exitCode = 42;
  }
} finally {
  rmSync(work, { recursive: true, force: true });
}
"#;
    let mut inspect = Command::new("node");
    inspect.args([
        "-e",
        INSPECT_IMPORTS,
        env!("CARGO"),
        env!("CARGO_MANIFEST_DIR"),
        CONSUMER,
    ]);
    if let Some(toolchain) = option_env!("RUSTUP_TOOLCHAIN") {
        inspect.env("RUSTUP_TOOLCHAIN", toolchain);
    }
    let status = inspect
        .status()
        .map_err(|_| "could not start WebAssembly import inspector")?;
    match status.code() {
        Some(0) => Ok(()),
        Some(42) => Err("specgraph assertion"),
        _ => Err("WebAssembly import inspection failed"),
    }
}

fn data(key: Key, value: Value) -> OwnProperty {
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

fn reference(name: &str) -> Result<Value, &'static str> {
    v4::intrinsic(name)
        .map(Value::Object)
        .ok_or("specgraph assertion")
}

fn value_from_predecessor(value: v3::Value) -> Value {
    match value {
        v3::Value::Undefined => Value::Undefined,
        v3::Value::NumberBits(bits) => Value::NumberBits(bits),
        v3::Value::String(text) => Value::String(text),
        v3::Value::Object(id) => Value::Object(Id::from_v3(id)),
        v3::Value::Symbol(id) => Value::Symbol(id),
    }
}

fn property_from_predecessor(own: &v3::OwnProperty) -> OwnProperty {
    let property = match own.property {
        v3::Property::Data { value, writable } => Property::Data {
            value: value_from_predecessor(value),
            writable,
        },
        v3::Property::Accessor { get, set } => Property::Accessor {
            get: get.map(Id::from_v3),
            set: set.map(Id::from_v3),
        },
    };
    OwnProperty {
        key: own.key,
        enumerable: own.enumerable,
        configurable: own.configurable,
        property,
    }
}

fn global_from_predecessor(global: &v3::Global) -> Global {
    let value = match global.value {
        v3::GlobalValue::Static(value) => GlobalValue::Static(value_from_predecessor(value)),
        v3::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
        v3::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
    };
    Global {
        name: global.name,
        value,
        writable: global.writable,
        enumerable: global.enumerable,
        configurable: global.configurable,
    }
}

fn hash_id(id: Id) -> u64 {
    let mut state = DefaultHasher::new();
    id.hash(&mut state);
    state.finish()
}

// check: INTRINSIC-V4-ID-1
#[test]
fn enumerates_exact_added_and_shared_identities() -> Result<(), &'static str> {
    let sorted: BTreeSet<&str> = v3::objects()
        .iter()
        .map(|id| id.name())
        .chain(ADDED_NAMES)
        .collect();
    let all = v4::objects();
    verdict(v4::PROFILE == "locked-realm-bootstrap-v4")?;
    verdict(sorted.len() == v3::objects().len() + ADDED_NAMES.len())?;
    verdict(all.iter().map(|id| id.name()).eq(sorted))?;
    verdict(all.iter().collect::<HashSet<_>>().len() == all.len())?;

    for id in all {
        verdict(v4::intrinsic(id.name()) == Some(*id))?;
        match v3::intrinsic(id.name()) {
            Some(old) => {
                verdict(Id::from_v3(old) == *id)?;
                verdict(hash_id(Id::from_v3(old)) == hash_id(*id))?;
                verdict(id.as_v3() == Some(old))?;
            }
            None => {
                verdict(ADDED_NAMES.contains(&id.name()) && id.as_v3().is_none())?;
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-V4-ID-1
#[test]
fn canonical_lookup_uses_exact_bytes() -> Result<(), &'static str> {
    let names: BTreeSet<_> = v3::objects()
        .iter()
        .map(|id| id.name())
        .chain(ADDED_NAMES)
        .collect();
    for name in [
        "",
        "String.prototype[Symbol.iterator]",
        "String.prototype.iterator",
        "String.prototype.[@@iterator]",
        "StringIterator.prototype",
        "StringIterator",
        "%StringIteratorPrototype%",
        "String.prototype[@@iterator]\0",
        "\u{feff}StringIteratorPrototype",
        " StringIteratorPrototype.next",
        "StringIteratorPrototype.next ",
    ] {
        verdict(v4::intrinsic(name).is_none())?;
    }

    let mut seed: u32 = 0xc9f4_2671;
    for original in names.iter().cycle().take(600) {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let offset = (seed as usize) % original.len();
        let mut bytes = original.as_bytes().to_vec();
        let byte = &mut bytes[offset];
        *byte = match seed >> 30 {
            0 if byte.is_ascii_alphabetic() => *byte ^ 32,
            1 => 0,
            2 => b' ',
            _ => b'_',
        };
        let query = String::from_utf8(bytes).map_err(|_| "non-ASCII query fixture")?;
        verdict(v4::intrinsic(&query).map(|id| id.name()) == names.get(query.as_str()).copied())?;
    }
    Ok(())
}

// check: INTRINSIC-V4-SHAPE-1, INTRINSIC-V4-CLOSED-1
#[test]
fn exact_delta_preserves_every_shared_object_row() -> Result<(), &'static str> {
    let iterator = v4::symbol("iterator").ok_or("specgraph assertion")?;
    let factory_descriptor = data(Key::Symbol(iterator), reference(FACTORY)?);
    for old_id in v3::objects() {
        let subject = v4::object(Id::from_v3(*old_id));
        let expected = v3::object(*old_id);
        verdict(
            subject.prototype == expected.prototype.map(Id::from_v3)
                && subject.call == expected.call
                && subject.construct == expected.construct
                && subject.extensible == expected.extensible,
        )?;
        let mut expected_own: Vec<_> = expected.own.iter().map(property_from_predecessor).collect();
        if old_id.name() == "String.prototype" {
            expected_own.push(factory_descriptor);
        }
        verdict(subject.own == expected_own)?;
    }
    Ok(())
}

// check: INTRINSIC-V4-SHAPE-1
#[test]
fn string_factory_and_iterator_have_exact_locked_shape() -> Result<(), &'static str> {
    let string = v4::intrinsic("String.prototype").ok_or("specgraph assertion")?;
    let iterator = v4::symbol("iterator").ok_or("specgraph assertion")?;
    let expected_string = [
        data(Key::String("length"), Value::NumberBits(0)),
        data(Key::String("constructor"), reference("String")?),
        data(
            Key::String("toString"),
            reference("String.prototype.toString")?,
        ),
        data(
            Key::String("valueOf"),
            reference("String.prototype.valueOf")?,
        ),
        data(Key::Symbol(iterator), reference(FACTORY)?),
    ];
    verdict(v4::object(string).own == expected_string)?;
    verdict(v4::own_symbol(string, iterator) == expected_string.last())?;
    verdict(v4::own_string(string, &units("[Symbol.iterator]")).is_none())?;

    let id = v4::intrinsic(PROTOTYPE).ok_or("specgraph assertion")?;
    let tag = v4::symbol("toStringTag").ok_or("specgraph assertion")?;
    let prototype = v4::object(id);
    let expected_prototype = [
        data(Key::String("next"), reference(NEXT)?),
        data(Key::Symbol(tag), Value::String("String Iterator")),
    ];
    verdict(
        prototype.prototype == v4::intrinsic("Iterator.prototype")
            && prototype.call == Dispatch::Absent
            && prototype.construct == Dispatch::Absent
            && !prototype.extensible
            && prototype.own == expected_prototype,
    )?;
    verdict(v4::own_string(id, &units("next")) == expected_prototype.first())?;
    verdict(v4::own_symbol(id, tag) == expected_prototype.last())?;
    verdict(v4::own_string(id, &units("constructor")).is_none())?;
    verdict(v4::own_symbol(id, iterator).is_none())?;

    for (identity, name) in [(FACTORY, "[Symbol.iterator]"), (NEXT, "next")] {
        let function = v4::intrinsic(identity).ok_or("specgraph assertion")?;
        let row = v4::object(function);
        let expected = [
            data(Key::String("length"), Value::NumberBits(0)),
            data(Key::String("name"), Value::String(name)),
        ];
        verdict(
            row.prototype == v4::intrinsic("Function.prototype")
                && row.call == Dispatch::Native
                && row.construct == Dispatch::Absent
                && !row.extensible
                && row.own == expected,
        )?;
    }

    let method_ids = [
        FACTORY,
        NEXT,
        "Iterator.prototype[@@iterator]",
        "ArrayIteratorPrototype.next",
        "MapIteratorPrototype.next",
    ];
    let actual: HashSet<_> = method_ids
        .iter()
        .map(|name| v4::intrinsic(name).ok_or("specgraph assertion"))
        .collect::<Result<_, _>>()?;
    verdict(actual.len() == method_ids.len())
}

// check: INTRINSIC-V4-SHAPE-1, INTRINSIC-V4-CLOSED-1
#[test]
fn descriptors_are_closed_frozen_and_lookup_matches_exact_keys() -> Result<(), &'static str> {
    let all: HashSet<_> = v4::objects().iter().copied().collect();
    let symbols: HashSet<_> = v4::symbols().iter().copied().collect();
    for id in &all {
        let row = v4::object(*id);
        let mut visited = HashSet::from([*id]);
        let mut parent = row.prototype;
        while let Some(edge) = parent {
            verdict(all.contains(&edge) && visited.insert(edge))?;
            parent = v4::object(edge).prototype;
        }
        verdict(!row.extensible)?;

        for own in row.own {
            verdict(!own.enumerable && !own.configurable)?;
            match own.key {
                Key::String(key) => {
                    let encoded = units(key);
                    verdict(v4::own_string(*id, &encoded) == Some(own))?;
                    let mut near = encoded.clone();
                    near.push(0);
                    verdict(v4::own_string(*id, &near).is_none())?;
                    verdict(v4::own_string(*id, &[0xd800]).is_none())?;
                }
                Key::Symbol(key) => {
                    verdict(symbols.contains(&key) && v4::own_symbol(*id, key) == Some(own))?;
                }
            }
            match own.property {
                Property::Data { value, writable } => {
                    verdict(!writable)?;
                    match value {
                        Value::Object(edge) => {
                            verdict(all.contains(&edge))?;
                            let target = v4::intrinsic(edge.name()).ok_or("specgraph assertion")?;
                            verdict(edge == target && hash_id(edge) == hash_id(target))?;
                        }
                        Value::Symbol(symbol) => verdict(symbols.contains(&symbol))?,
                        _ => {}
                    }
                }
                Property::Accessor { get, set } => {
                    verdict(get.into_iter().chain(set).all(|edge| all.contains(&edge)))?;
                }
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-V4-GLOBALS-1
#[test]
fn ordered_all_global_and_protected_metadata_matches_v3() -> Result<(), &'static str> {
    let expected: Vec<_> = v3::initial_globals()
        .iter()
        .map(global_from_predecessor)
        .collect();
    verdict(v4::initial_globals() == expected)?;
    verdict(!expected.iter().any(|entry| entry.name == "StringIterator"))?;
    for name in expected
        .iter()
        .map(|entry| entry.name)
        .chain(["eval", "Function"])
    {
        let exact = units(name);
        verdict(v4::is_protected(&exact) && v3::is_protected(&exact))?;
        let mut alternate_case = exact.clone();
        alternate_case[0] ^= 32;
        let mut nul_suffix = exact.clone();
        nul_suffix.push(0);
        let mut bom_prefix = vec![0xfeff];
        bom_prefix.extend(exact);
        for changed in [alternate_case, nul_suffix, bom_prefix] {
            verdict(v4::is_protected(&changed) == v3::is_protected(&changed))?;
        }
    }
    for query in [&[][..], &[0xd800][..], &[0, 0xfeff][..]] {
        verdict(!v4::is_protected(query) && !v3::is_protected(query))?;
    }
    Ok(())
}

// check: INTRINSIC-V4-GLOBALS-1
#[test]
fn symbols_keep_exact_predecessor_identities() -> Result<(), &'static str> {
    verdict(v4::symbols() == v3::symbols())?;
    for id in v3::symbols() {
        let name = id.name();
        verdict(v4::symbol(name) == Some(*id))?;
        for near in [
            format!("Symbol.{name}"),
            format!("{name}\0"),
            format!("\u{feff}{name}"),
            name.to_ascii_uppercase(),
        ] {
            verdict(v4::symbol(&near) == v3::symbol(&near))?;
        }
    }
    Ok(())
}
