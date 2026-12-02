#![forbid(unsafe_code)]

use pigiron_object_descriptors::{
    can_delete, define, has_ordinary_integrity, same_number, set_ordinary_integrity, Change,
    Descriptor, Integrity, Patch, PatchKind, Property,
};

const DEFINE_VECTORS: &str = "
- | 0 | G | Rejected
- | 1 | G | Replace D(u,0,0,0)
- | 1 | D w=1 e=1 | Replace D(u,1,1,0)
- | 1 | A g=g c=1 | Replace A(g,-,0,1)
D(3,1,1,1) | 1 | A | Unchanged
D(3,1,1,0) | 1 | G c=1 | Rejected
D(3,1,1,0) | 0 | D v=4 e=0 | Rejected
D(3,1,1,0) | 0 | D v=4 e=1 c=0 | Replace D(4,1,1,0)
D(3,1,1,1) | 0 | G e=0 | Replace D(3,1,0,1)
D(3,1,1,1) | 0 | A s=h | Replace A(-,h,1,1)
A(g,h,1,1) | 0 | D w=1 c=0 | Replace D(u,1,1,0)
A(g,h,1,0) | 1 | D v=3 | Rejected
D(3,1,1,0) | 1 | A g=g | Rejected
D(3,1,0,0) | 0 | D v=4 w=0 | Replace D(4,0,0,0)
D(3,0,0,0) | 1 | D w=1 | Rejected
D(3,0,0,0) | 1 | D v=u | Rejected
D(+0,0,0,0) | 0 | D v=-0 | Rejected
D(-0,0,0,0) | 0 | D v=-0 | Unchanged
D(nan1,0,0,0) | 0 | D v=nan2 | Unchanged
D(nan1,0,0,0) | 0 | D v=3 | Rejected
D(r1,0,0,0) | 0 | D v=r1 | Unchanged
D(r1,0,0,0) | 0 | D v=r2 | Rejected
D(3,0,0,1) | 0 | D v=u | Replace D(u,0,0,1)
A(g,h,0,0) | 0 | A g=g s=h | Unchanged
A(g,h,0,0) | 0 | A g=- | Rejected
A(g,-,0,0) | 0 | A s=h | Rejected
A(g,h,0,0) | 0 | A s=g | Rejected
A(g,-,0,0) | 0 | A s=- | Unchanged
A(g,h,0,1) | 0 | A s=- | Replace A(g,-,0,1)
";

const INTEGRITY_VECTORS: &str = "
(1; []) | 0 / 0 | - | - | -
(0; []) | 1 / 1 | - | - | -
(0; [A(g,-,1,1)]) | 0 / 0 | - | - | -
(1; []) | 0 / 0 | Frozen | 1 | (0; [])
(1; [D(r1,1,1,1), A(g,h,0,1)]) | 0 / 0 | Sealed | 1 | (0; [D(r1,1,1,0), A(g,h,0,0)])
(0; [D(r1,1,1,0), A(g,h,0,0)]) | 1 / 0 | Frozen | 1 | (0; [D(r1,0,1,0), A(g,h,0,0)])
(0; [D(r1,0,1,0), A(g,h,0,0)]) | 1 / 1 | Frozen | 0 | (0; [D(r1,0,1,0), A(g,h,0,0)])
(0; [A(g,h,0,1)]) | 0 / 0 | Frozen | 1 | (0; [A(g,h,0,0)])
";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Value {
    Undefined,
    Number(u64),
    Object(u8),
}

type Desc = Descriptor<Value, u8>;
type Edit = Patch<Value, u8>;
type Verdict = Result<(), &'static str>;
type Parsed<T> = Result<T, &'static str>;

const UNDEFINED: Value = Value::Undefined;
const BAD_VECTOR: &str = "invalid descriptor test vector";

fn same_value(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(left), Value::Number(right)) => {
            same_number(f64::from_bits(*left), f64::from_bits(*right))
        }
        _ => left == right,
    }
}

fn same_value_model(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(left), Value::Number(right)) => {
            left == right || (f64::from_bits(*left).is_nan() && f64::from_bits(*right).is_nan())
        }
        _ => left == right,
    }
}

fn verdict(satisfied: bool) -> Verdict {
    if satisfied {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

fn flag(text: &str) -> Parsed<bool> {
    match text {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err(BAD_VECTOR),
    }
}

fn value(text: &str) -> Parsed<Value> {
    match text {
        "u" => Ok(UNDEFINED),
        "r1" => Ok(Value::Object(1)),
        "r2" => Ok(Value::Object(2)),
        "nan1" => Ok(Value::Number(0x7ff8_0000_0000_0001)),
        "nan2" => Ok(Value::Number(0xfff8_0000_0000_0002)),
        _ => text
            .parse::<f64>()
            .map(|number| Value::Number(number.to_bits()))
            .map_err(|_| BAD_VECTOR),
    }
}

fn callable(text: &str) -> Parsed<Option<u8>> {
    match text {
        "-" => Ok(None),
        "g" => Ok(Some(1)),
        "h" => Ok(Some(2)),
        _ => Err(BAD_VECTOR),
    }
}

fn descriptor(text: &str) -> Parsed<Desc> {
    let (kind, fields) = text.split_once('(').ok_or(BAD_VECTOR)?;
    let fields = fields.strip_suffix(')').ok_or(BAD_VECTOR)?;
    let fields: Vec<_> = fields.split(',').collect();
    let [first, second, enumerable, configurable] = fields.as_slice() else {
        return Err(BAD_VECTOR);
    };
    let kind = match kind {
        "D" => Property::Data {
            value: value(first)?,
            writable: flag(second)?,
        },
        "A" => Property::Accessor {
            get: callable(first)?,
            set: callable(second)?,
        },
        _ => return Err(BAD_VECTOR),
    };
    Ok(Descriptor {
        kind,
        enumerable: flag(enumerable)?,
        configurable: flag(configurable)?,
    })
}

fn patch(text: &str) -> Parsed<Edit> {
    let mut fields = text.split_whitespace();
    let kind = fields.next().ok_or(BAD_VECTOR)?;
    let mut enumerable = None;
    let mut configurable = None;
    let mut data_value = None;
    let mut writable = None;
    let mut get = None;
    let mut set = None;
    for field in fields {
        let (name, content) = field.split_once('=').ok_or(BAD_VECTOR)?;
        match name {
            "e" => enumerable = Some(flag(content)?),
            "c" => configurable = Some(flag(content)?),
            "v" => data_value = Some(value(content)?),
            "w" => writable = Some(flag(content)?),
            "g" => get = Some(callable(content)?),
            "s" => set = Some(callable(content)?),
            _ => return Err(BAD_VECTOR),
        }
    }
    let kind = match kind {
        "G" => PatchKind::Generic,
        "D" => PatchKind::Data {
            value: data_value,
            writable,
        },
        "A" => PatchKind::Accessor { get, set },
        _ => return Err(BAD_VECTOR),
    };
    Ok(Patch {
        kind,
        enumerable,
        configurable,
    })
}

fn integrity_state(text: &str) -> Parsed<(bool, Vec<Desc>)> {
    let text = text
        .strip_prefix('(')
        .and_then(|text| text.strip_suffix("])"))
        .ok_or(BAD_VECTOR)?;
    let (extensible, own) = text.split_once("; [").ok_or(BAD_VECTOR)?;
    let own = if own.is_empty() {
        Vec::new()
    } else {
        own.split(", ").map(descriptor).collect::<Parsed<_>>()?
    };
    Ok((flag(extensible)?, own))
}

// check: DESC-SAME-1, DESC-NEW-1, DESC-COMMON-1, DESC-KIND-1, DESC-DATA-1, DESC-ACCESS-1, DESC-RESULT-1
#[test]
fn definition_vectors() -> Result<(), &'static str> {
    for row in DEFINE_VECTORS.lines().filter(|row| !row.is_empty()) {
        let columns: Vec<_> = row.split(" | ").collect();
        let [current, extensible, edit, outcome] = columns.as_slice() else {
            return Err(BAD_VECTOR);
        };
        let previous = if *current == "-" {
            None
        } else {
            Some(descriptor(current)?)
        };
        let expected = match *outcome {
            "Rejected" => Change::Rejected,
            "Unchanged" => Change::Unchanged,
            replace => Change::Replace(descriptor(
                replace.strip_prefix("Replace ").ok_or(BAD_VECTOR)?,
            )?),
        };
        let actual = define(
            previous.as_ref(),
            flag(extensible)?,
            &patch(edit)?,
            &UNDEFINED,
            same_value,
        );
        if actual != expected {
            eprintln!("{row}: expected {expected:?}, received {actual:?}");
            return verdict(false);
        }
    }
    Ok(())
}

// check: DESC-SEAL-1, DESC-TEST-1
#[test]
fn integrity_vectors() -> Result<(), &'static str> {
    for row in INTEGRITY_VECTORS.lines().filter(|row| !row.is_empty()) {
        let columns: Vec<_> = row.split(" | ").collect();
        let [input, has, set, changed, output] = columns.as_slice() else {
            return Err(BAD_VECTOR);
        };
        let (mut extensible, mut own) = integrity_state(input)?;
        let (sealed, frozen) = has.split_once(" / ").ok_or(BAD_VECTOR)?;
        verdict(
            has_ordinary_integrity(extensible, &own, Integrity::Sealed) == flag(sealed)?
                && has_ordinary_integrity(extensible, &own, Integrity::Frozen) == flag(frozen)?,
        )?;
        let level = match *set {
            "-" => continue,
            "Sealed" => Integrity::Sealed,
            "Frozen" => Integrity::Frozen,
            _ => return Err(BAD_VECTOR),
        };
        verdict(
            set_ordinary_integrity(&mut extensible, &mut own, level) == flag(changed)?
                && (extensible, own) == integrity_state(output)?,
        )?;
    }
    Ok(())
}

// check: DESC-DELETE-1
#[test]
fn deletion_vectors() -> Result<(), &'static str> {
    verdict(
        can_delete::<Value, u8>(None)
            && can_delete(Some(&descriptor("A(g,h,0,1)")?))
            && !can_delete(Some(&descriptor("D(3,1,1,0)")?)),
    )
}

// check: DESC-SAME-1
#[test]
fn same_value_matches_binary64_encodings() -> Result<(), &'static str> {
    let encodings = [
        0,
        1,
        0x8000_0000_0000_0000,
        0x8000_0000_0000_0001,
        0x3ff0_0000_0000_0000,
        0xbff0_0000_0000_0000,
        0x7fef_ffff_ffff_ffff,
        0x7ff0_0000_0000_0000,
        0xfff0_0000_0000_0000,
        0x7ff0_0000_0000_0001,
        0x7ff8_0000_0000_0001,
        0xfff8_0000_0000_0002,
    ];
    for left in encodings {
        for right in encodings {
            verdict(
                same_number(f64::from_bits(left), f64::from_bits(right))
                    == same_value_model(&Value::Number(left), &Value::Number(right)),
            )?;
        }
    }
    Ok(())
}

// Build the candidate as an ordinary overwrite, then evaluate invariants on
// the old and candidate descriptors. The model does not call the unit.
fn reference_define(previous: Option<&Desc>, extensible: bool, edit: &Edit) -> Change<Value, u8> {
    let baseline = previous.cloned().unwrap_or(Descriptor {
        kind: Property::Data {
            value: UNDEFINED,
            writable: false,
        },
        enumerable: false,
        configurable: false,
    });
    let kind = match edit.kind {
        PatchKind::Data { value, writable } if value.is_some() || writable.is_some() => {
            let (old_value, old_writable) = match baseline.kind {
                Property::Data { value, writable } => (value, writable),
                Property::Accessor { .. } => (UNDEFINED, false),
            };
            Property::Data {
                value: value.unwrap_or(old_value),
                writable: writable.unwrap_or(old_writable),
            }
        }
        PatchKind::Accessor { get, set } if get.is_some() || set.is_some() => {
            let (old_get, old_set) = match baseline.kind {
                Property::Data { .. } => (None, None),
                Property::Accessor { get, set } => (get, set),
            };
            Property::Accessor {
                get: get.unwrap_or(old_get),
                set: set.unwrap_or(old_set),
            }
        }
        _ => baseline.kind,
    };
    let merged = Descriptor {
        kind,
        enumerable: edit.enumerable.unwrap_or(baseline.enumerable),
        configurable: edit.configurable.unwrap_or(baseline.configurable),
    };
    let Some(old) = previous else {
        return if extensible {
            Change::Replace(merged)
        } else {
            Change::Rejected
        };
    };
    let (kind_change_allowed, kind_equal) = match (&old.kind, &merged.kind) {
        (
            Property::Data {
                value: before,
                writable: was_writable,
            },
            Property::Data {
                value: after,
                writable: is_writable,
            },
        ) => {
            let same_value = same_value_model(before, after);
            let equal = same_value && was_writable == is_writable;
            (equal || *was_writable, equal)
        }
        (Property::Accessor { .. }, Property::Accessor { .. }) => {
            let equal = old.kind == merged.kind;
            (equal, equal)
        }
        _ => (false, false),
    };
    let enumerable_equal = old.enumerable == merged.enumerable;
    if !old.configurable && (!enumerable_equal || merged.configurable || !kind_change_allowed) {
        Change::Rejected
    } else if kind_equal && enumerable_equal && old.configurable == merged.configurable {
        Change::Unchanged
    } else {
        Change::Replace(merged)
    }
}

fn transition_domain() -> (Vec<Desc>, Vec<Edit>) {
    let values = [
        UNDEFINED,
        Value::Object(1),
        Value::Object(2),
        Value::Number(0),
        Value::Number(0x8000_0000_0000_0000),
        Value::Number(0x7ff8_0000_0000_0001),
        Value::Number(0xfff8_0000_0000_0002),
        Value::Number(3_f64.to_bits()),
    ];
    let callables = [None, Some(1), Some(2)];
    let flags = [false, true];
    let optional_flags = [None, Some(false), Some(true)];
    let mut descriptors = Vec::new();
    for enumerable in flags {
        for configurable in flags {
            for value in values {
                for writable in flags {
                    descriptors.push(Descriptor {
                        kind: Property::Data { value, writable },
                        enumerable,
                        configurable,
                    });
                }
            }
            for get in callables {
                for set in callables {
                    descriptors.push(Descriptor {
                        kind: Property::Accessor { get, set },
                        enumerable,
                        configurable,
                    });
                }
            }
        }
    }
    let mut patches = Vec::new();
    for enumerable in optional_flags {
        for configurable in optional_flags {
            patches.push(Patch {
                kind: PatchKind::Generic,
                enumerable,
                configurable,
            });
            for value in [None].into_iter().chain(values.map(Some)) {
                for writable in optional_flags {
                    patches.push(Patch {
                        kind: PatchKind::Data { value, writable },
                        enumerable,
                        configurable,
                    });
                }
            }
            for get in [None].into_iter().chain(callables.map(Some)) {
                for set in [None].into_iter().chain(callables.map(Some)) {
                    patches.push(Patch {
                        kind: PatchKind::Accessor { get, set },
                        enumerable,
                        configurable,
                    });
                }
            }
        }
    }
    (descriptors, patches)
}

// check: DESC-NEW-1, DESC-COMMON-1, DESC-KIND-1, DESC-DATA-1, DESC-ACCESS-1, DESC-RESULT-1
#[test]
fn transitions_match_reference() -> Result<(), &'static str> {
    let (descriptors, patches) = transition_domain();
    for previous in [None].into_iter().chain(descriptors.iter().map(Some)) {
        for extensible in [false, true] {
            for edit in &patches {
                let expected = reference_define(previous, extensible, edit);
                let actual = define(previous, extensible, edit, &UNDEFINED, same_value_model);
                if actual != expected {
                    eprintln!(
                        "{previous:?}, extensible={extensible}, {edit:?}: expected {expected:?}, received {actual:?}"
                    );
                    return verdict(false);
                }
            }
        }
    }
    Ok(())
}

// check: DESC-DELETE-1, DESC-SEAL-1, DESC-TEST-1
#[test]
fn integrity_flags_match_reference_and_preserve_descriptor_fields() -> Result<(), &'static str> {
    let (descriptors, _) = transition_domain();
    for input in descriptors.chunks(2) {
        for initially_extensible in [false, true] {
            for level in [Integrity::Sealed, Integrity::Frozen] {
                let mut extensible = initially_extensible;
                let mut own = input.to_vec();
                let mut expected = input.to_vec();
                let frozen = level == Integrity::Frozen;
                for entry in &mut expected {
                    entry.configurable = false;
                    if let Property::Data { writable, .. } = &mut entry.kind {
                        *writable &= !frozen;
                    }
                }
                let should_change = initially_extensible || input != expected;
                verdict(has_ordinary_integrity(extensible, &own, level) != should_change)?;
                let changed = set_ordinary_integrity(&mut extensible, &mut own, level);
                verdict(changed == should_change && !extensible && own == expected)?;
                verdict(has_ordinary_integrity(extensible, &own, level))?;
                for entry in &own {
                    verdict(!can_delete(Some(entry)))?;
                }
                verdict(!set_ordinary_integrity(&mut extensible, &mut own, level))?;
                verdict(!extensible && own == expected)?;
            }
        }
    }
    Ok(())
}
