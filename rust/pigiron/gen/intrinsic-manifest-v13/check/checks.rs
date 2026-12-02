#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v12 as previous;
use pigiron_intrinsic_manifest_v13 as current;

use std::any::TypeId;

use current::{Dispatch, GlobalValue, Id, Key, OwnProperty, Property, ScalarSlot, SymbolId, Value};

type Check = Result<(), &'static str>;

fn verify(condition: bool) -> Check {
    if condition {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

fn canonical(name: &str) -> Result<Id, &'static str> {
    current::intrinsic(name).ok_or("specgraph assertion")
}

fn utf16(name: &str) -> Vec<u16> {
    name.encode_utf16().collect()
}

#[derive(Clone, Copy)]
enum KeySpec {
    String(&'static str),
    Tag,
}

#[derive(Clone, Copy)]
enum ValueSpec {
    One,
    Text(&'static str),
    Ref(&'static str),
}

use KeySpec::{String as Str, Tag};
use ValueSpec::{One, Ref, Text};

struct Row {
    name: &'static str,
    prototype: &'static str,
    call: Dispatch,
    construct: Dispatch,
    own: &'static [(KeySpec, ValueSpec)],
}

use Dispatch::{Absent, Native, ThrowTypeError};

const ROWS: &[Row] = &[
    Row {
        name: "Generator.prototype",
        prototype: "Iterator.prototype",
        call: Absent,
        construct: Absent,
        own: &[
            (Str("constructor"), Ref("GeneratorFunction.prototype")),
            (Str("next"), Ref("Generator.prototype.next")),
            (Str("return"), Ref("Generator.prototype.return")),
            (Str("throw"), Ref("Generator.prototype.throw")),
            (Tag, Text("Generator")),
        ],
    },
    Row {
        name: "Generator.prototype.next",
        prototype: "Function.prototype",
        call: Native,
        construct: Absent,
        own: &[(Str("length"), One), (Str("name"), Text("next"))],
    },
    Row {
        name: "Generator.prototype.return",
        prototype: "Function.prototype",
        call: Native,
        construct: Absent,
        own: &[(Str("length"), One), (Str("name"), Text("return"))],
    },
    Row {
        name: "Generator.prototype.throw",
        prototype: "Function.prototype",
        call: Native,
        construct: Absent,
        own: &[(Str("length"), One), (Str("name"), Text("throw"))],
    },
    Row {
        name: "GeneratorFunction.prototype",
        prototype: "Function.prototype",
        call: Absent,
        construct: Absent,
        own: &[
            (Str("constructor"), Ref("InertGeneratorFunction")),
            (Str("prototype"), Ref("Generator.prototype")),
            (Tag, Text("GeneratorFunction")),
        ],
    },
    Row {
        name: "InertGeneratorFunction",
        prototype: "InertFunction",
        call: ThrowTypeError,
        construct: ThrowTypeError,
        own: &[
            (Str("length"), One),
            (Str("name"), Text("GeneratorFunction")),
            (Str("prototype"), Ref("GeneratorFunction.prototype")),
        ],
    },
];

fn predecessor_symbol(label: &str) -> Result<SymbolId, &'static str> {
    previous::symbols()
        .iter()
        .copied()
        .find(|symbol| {
            let name = symbol.name();
            name == label || name.strip_prefix("Symbol.") == Some(label)
        })
        .ok_or("missing predecessor symbol fixture")
}

fn lookup(id: Id, key: Key) -> Option<&'static OwnProperty> {
    match key {
        Key::String(name) => current::own_string(id, &utf16(name)),
        Key::Symbol(symbol) => current::own_symbol(id, symbol),
    }
}

fn reopen_value(value: Value) -> Check {
    if let Value::Object(id) = value {
        verify(current::intrinsic(id.name()) == Some(id))?;
    }
    Ok(())
}

fn frozen(key: Key, value: Value) -> OwnProperty {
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

fn lift_value(value: previous::Value) -> Value {
    match value {
        previous::Value::Undefined => Value::Undefined,
        previous::Value::NumberBits(bits) => Value::NumberBits(bits),
        previous::Value::String(text) => Value::String(text),
        previous::Value::Object(id) => Value::Object(Id::from_v12(id)),
        previous::Value::Symbol(symbol) => Value::Symbol(symbol),
    }
}

fn lift_property(property: previous::Property) -> Property {
    match property {
        previous::Property::Data { value, writable } => Property::Data {
            value: lift_value(value),
            writable,
        },
        previous::Property::Accessor { get, set } => Property::Accessor {
            get: get.map(Id::from_v12),
            set: set.map(Id::from_v12),
        },
    }
}

fn lift_global(value: previous::GlobalValue) -> GlobalValue {
    match value {
        previous::GlobalValue::Static(value) => GlobalValue::Static(lift_value(value)),
        previous::GlobalValue::CompartmentGlobal => GlobalValue::CompartmentGlobal,
        previous::GlobalValue::CompartmentConstructor => GlobalValue::CompartmentConstructor,
    }
}

fn edits(name: &str) -> Vec<String> {
    let mut result = vec![
        format!("\u{feff}{name}"),
        format!("{name}\0"),
        format!("{name}.extra"),
        format!(" {name}"),
        format!("{name} "),
        format!("%{name}%"),
        format!("{name}\u{301}"),
        format!("{name}\u{fffd}"),
        format!("{name}\u{10000}"),
    ];
    for (position, c) in name.char_indices().filter(|(_, c)| c.is_ascii_alphabetic()) {
        let mut text = name.to_owned();
        let other = if c.is_ascii_uppercase() {
            c.to_ascii_lowercase()
        } else {
            c.to_ascii_uppercase()
        };
        text.replace_range(position..position + 1, &other.to_string());
        result.push(text);
    }
    result
}

// check: INTRINSIC-V13-ID-1
#[test]
fn exact_sorted_enumeration_and_bridge() -> Result<(), &'static str> {
    verify(current::PROFILE == "locked-realm-bootstrap-v13")?;
    verify(TypeId::of::<Id>() != TypeId::of::<previous::Id>())?;
    verify(TypeId::of::<Value>() != TypeId::of::<previous::Value>())?;
    verify(TypeId::of::<Property>() != TypeId::of::<previous::Property>())?;
    verify(TypeId::of::<OwnProperty>() != TypeId::of::<previous::OwnProperty>())?;
    verify(TypeId::of::<current::Object>() != TypeId::of::<previous::Object>())?;
    verify(TypeId::of::<GlobalValue>() != TypeId::of::<previous::GlobalValue>())?;
    verify(TypeId::of::<current::Global>() != TypeId::of::<previous::Global>())?;
    let mut expected: Vec<_> = previous::objects().iter().map(|id| id.name()).collect();
    expected.extend(ROWS.iter().map(|row| row.name));
    expected.sort_unstable_by(|left, right| left.as_bytes().cmp(right.as_bytes()));
    let actual: Vec<_> = current::objects().iter().map(|id| id.name()).collect();
    verify(expected == actual)?;

    for &prior in previous::objects() {
        let lifted = Id::from_v12(prior);
        verify(lifted.name() == prior.name())?;
        verify(lifted.as_v12() == Some(prior))?;
        verify(current::intrinsic(prior.name()) == Some(lifted))?;
    }
    for (&id, name) in current::objects().iter().zip(expected) {
        verify(current::intrinsic(name) == Some(id))?;
        verify(id.as_v12() == previous::intrinsic(name))?;
        if let Some(prior) = id.as_v12() {
            verify(Id::from_v12(prior) == id)?;
        }
    }
    for row in ROWS {
        verify(previous::intrinsic(row.name).is_none())?;
        verify(canonical(row.name)?.as_v12().is_none())?;
    }
    Ok(())
}

// check: INTRINSIC-V13-ID-1
#[test]
fn only_exact_utf8_identity_names() -> Result<(), &'static str> {
    let mut registered: Vec<_> = previous::objects().iter().map(|id| id.name()).collect();
    registered.extend(ROWS.iter().map(|row| row.name));
    for name in &registered {
        for candidate in edits(name) {
            if !registered.contains(&candidate.as_str()) {
                verify(current::intrinsic(&candidate).is_none())?;
            }
        }
    }
    for name in [
        "",
        "\0",
        "Generator",
        "GeneratorFunction",
        "GeneratorPrototype",
        "%GeneratorPrototype%",
        "GeneratorFunction.prototype.prototype",
        "%GeneratorFunction.prototype.prototype%",
        "Generator.prototype[@@iterator]",
        "Generator.prototype[Symbol.iterator]",
        "Generator.prototype[@@toStringTag]",
    ] {
        verify(current::intrinsic(name).is_none())?;
    }
    Ok(())
}

// check: INTRINSIC-V13-SHAPE-1, INTRINSIC-V13-ID-1
#[test]
fn added_objects_match_the_ordered_table() -> Result<(), &'static str> {
    let tag = predecessor_symbol("toStringTag")?;
    let iterator = predecessor_symbol("iterator")?;
    for row in ROWS {
        let id = canonical(row.name)?;
        let object = current::object(id);
        verify(object.prototype == Some(canonical(row.prototype)?))?;
        verify(object.call == row.call)?;
        verify(object.construct == row.construct)?;
        verify(!object.extensible)?;
        verify(current::scalar_slot(id).is_none())?;
        verify(object.own.len() == row.own.len())?;
        for (&actual, &(key, value)) in object.own.iter().zip(row.own) {
            let key = match key {
                Str(text) => Key::String(text),
                Tag => Key::Symbol(tag),
            };
            let value = match value {
                One => Value::NumberBits(1.0_f64.to_bits()),
                Text(text) => Value::String(text),
                Ref(name) => Value::Object(canonical(name)?),
            };
            let expected = frozen(key, value);
            verify(actual == expected)?;
            let reopened = canonical(id.name())?;
            verify(lookup(reopened, key) == Some(&expected))?;
            reopen_value(value)?;
        }
        verify(current::own_symbol(id, iterator).is_none())?;
    }

    let mut distinct = std::collections::HashSet::new();
    for row in ROWS {
        verify(distinct.insert(canonical(row.name)?))?;
    }
    Ok(())
}

// check: INTRINSIC-V13-SHAPE-1
#[test]
fn generator_reaches_the_existing_iterator_identity_method() -> Result<(), &'static str> {
    let iterator = predecessor_symbol("iterator")?;
    let generator = canonical("Generator.prototype")?;
    let parent = canonical("Iterator.prototype")?;
    verify(current::object(generator).prototype == Some(parent))?;
    verify(current::own_symbol(generator, iterator).is_none())?;
    let prior_parent =
        previous::intrinsic("Iterator.prototype").ok_or("missing predecessor iterator fixture")?;
    let prior = previous::own_symbol(prior_parent, iterator)
        .ok_or("missing predecessor iterator method fixture")?;
    let Property::Data {
        value: Value::Object(method),
        ..
    } = lift_property(prior.property)
    else {
        return Err("invalid predecessor iterator method fixture");
    };
    let descriptor = current::own_symbol(parent, iterator).ok_or("specgraph assertion")?;
    verify(descriptor.property == lift_property(prior.property))?;
    verify(method == canonical(method.name())?)?;
    verify(current::object(method).call == Native)
}

// check: INTRINSIC-V13-SHAPE-1
#[test]
fn every_predecessor_object_and_descriptor_lifts() -> Result<(), &'static str> {
    for &prior in previous::objects() {
        let id = Id::from_v12(prior);
        let expected = previous::object(prior);
        let actual = current::object(id);
        let expected_call: Dispatch = expected.call;
        let expected_scalar: Option<ScalarSlot> = previous::scalar_slot(prior);
        verify(actual.prototype == expected.prototype.map(Id::from_v12))?;
        verify(actual.call == expected_call)?;
        verify(actual.construct == expected.construct)?;
        verify(actual.extensible == expected.extensible)?;
        verify(current::scalar_slot(id) == expected_scalar)?;
        verify(actual.own.len() == expected.own.len())?;
        for (&descriptor, &prior_descriptor) in actual.own.iter().zip(expected.own) {
            let expected = OwnProperty {
                key: prior_descriptor.key,
                enumerable: prior_descriptor.enumerable,
                configurable: prior_descriptor.configurable,
                property: lift_property(prior_descriptor.property),
            };
            verify(descriptor == expected)?;
            verify(lookup(id, expected.key) == Some(&expected))?;
            match descriptor.property {
                Property::Data { value, .. } => reopen_value(value)?,
                Property::Accessor { get, set } => {
                    for method in [get, set].into_iter().flatten() {
                        reopen_value(Value::Object(method))?;
                    }
                }
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-V13-SHAPE-1
#[test]
fn exact_string_and_symbol_property_admission() -> Result<(), &'static str> {
    verify(current::symbols() == previous::symbols())?;
    for &symbol in previous::symbols() {
        verify(current::symbol(symbol.name()) == Some(symbol))?;
        for candidate in edits(symbol.name()) {
            verify(current::symbol(&candidate) == previous::symbol(&candidate))?;
        }
    }

    for &id in current::objects() {
        let own = current::object(id).own;
        // Compare the query to the ordered descriptor surface as raw code units.
        let exact_string = |candidate: &[u16]| {
            own.iter().find(|entry| match entry.key {
                Key::String(name) => name.encode_utf16().eq(candidate.iter().copied()),
                Key::Symbol(_) => false,
            })
        };
        for &symbol in previous::symbols() {
            let expected = own.iter().find(|entry| entry.key == Key::Symbol(symbol));
            verify(current::own_symbol(id, symbol) == expected)?;
            let name = symbol.name();
            let label = name.strip_prefix("Symbol.").unwrap_or(name);
            for spelling in [
                name.to_owned(),
                format!("Symbol.{label}"),
                format!("@@{label}"),
                format!("[Symbol.{label}]"),
            ] {
                let candidate = utf16(&spelling);
                verify(current::own_string(id, &candidate) == exact_string(&candidate))?;
            }
        }
        for units in [vec![], vec![0], vec![0xd800], vec![0xdc00], vec![0xfffd]] {
            verify(current::own_string(id, &units) == exact_string(&units))?;
        }
        for descriptor in own {
            let Key::String(name) = descriptor.key else {
                continue;
            };
            for candidate in edits(name) {
                let units = utf16(&candidate);
                verify(current::own_string(id, &units) == exact_string(&units))?;
            }
            let units = utf16(name);
            for position in 0..=units.len() {
                for inserted in [0, 0xd800, 0xdc00, 0xfeff] {
                    let mut candidate = units.clone();
                    candidate.insert(position, inserted);
                    verify(current::own_string(id, &candidate) == exact_string(&candidate))?;
                }
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-V13-SHAPE-1
#[test]
fn globals_and_protected_names_are_preserved() -> Result<(), &'static str> {
    let prior = previous::initial_globals();
    let actual = current::initial_globals();
    verify(actual.len() == prior.len())?;
    for (recipe, expected) in actual.iter().zip(prior) {
        verify(recipe.name == expected.name)?;
        verify(recipe.value == lift_global(expected.value))?;
        verify(recipe.writable == expected.writable)?;
        verify(recipe.enumerable == expected.enumerable)?;
        verify(recipe.configurable == expected.configurable)?;
        if let GlobalValue::Static(value) = recipe.value {
            reopen_value(value)?;
        }
    }

    let names = prior
        .iter()
        .map(|recipe| recipe.name)
        .chain(previous::objects().iter().map(|id| id.name()))
        .chain(ROWS.iter().map(|row| row.name))
        .chain([
            "",
            "Generator",
            "GeneratorFunction",
            "GeneratorPrototype",
            "GeneratorFunctionPrototype",
            "eval",
            "globalThis",
            "Compartment",
            "undefined",
            "NaN",
            "Infinity",
        ]);

    for name in names {
        for text in std::iter::once(name.to_owned()).chain(edits(name)) {
            let units = utf16(&text);
            verify(current::is_protected(&units) == previous::is_protected(&units))?;
            for trailing in [0, 0xd800, 0xdc00] {
                let mut malformed = units.clone();
                malformed.push(trailing);
                verify(current::is_protected(&malformed) == previous::is_protected(&malformed))?;
            }
        }
    }
    Ok(())
}

struct ProbeGenerator(u32);

impl ProbeGenerator {
    fn next(&mut self) -> u32 {
        let mut state = self.0;
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        self.0 = state;
        state
    }
}

// check: INTRINSIC-V13-ID-1, INTRINSIC-V13-SHAPE-1
#[test]
fn seeded_name_and_property_lookups_match_exact_equality() -> Result<(), &'static str> {
    let names = previous::objects()
        .iter()
        .map(|id| id.name())
        .chain(ROWS.iter().map(|row| row.name))
        .collect::<Vec<_>>();
    let mut random = ProbeGenerator(0x87a1_29ce);
    for _ in 0..512 {
        let base = names[random.next() as usize % names.len()];
        let mut probe = base.to_owned();
        let characters: Vec<_> = base
            .char_indices()
            .map(|(index, _)| index)
            .chain([base.len()])
            .collect();
        let position = characters[random.next() as usize % characters.len()];
        if random.next() % 2 == 0 {
            let inserted = char::from_u32(random.next() % 0x11_0000).unwrap_or('\0');
            probe.insert(position, inserted);
        }
        let expected = names.contains(&probe.as_str()).then_some(probe.as_str());
        verify(current::intrinsic(&probe).map(Id::name) == expected)?;

        let id = canonical(base)?;
        let own = current::object(id).own;
        let strings = own
            .iter()
            .filter_map(|descriptor| match descriptor.key {
                Key::String(name) => Some((name, descriptor)),
                Key::Symbol(_) => None,
            })
            .collect::<Vec<_>>();
        let mut probe = if strings.is_empty() {
            Vec::new()
        } else {
            utf16(strings[random.next() as usize % strings.len()].0)
        };
        if random.next() % 2 == 0 {
            let position = random.next() as usize % (probe.len() + 1);
            probe.insert(position, random.next() as u16);
        }
        let expected = strings.iter().find_map(|&(name, descriptor)| {
            name.encode_utf16()
                .eq(probe.iter().copied())
                .then_some(descriptor)
        });
        verify(current::own_string(id, &probe) == expected)?;
        verify(current::is_protected(&probe) == previous::is_protected(&probe))?;
    }
    Ok(())
}
