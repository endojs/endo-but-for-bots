#![forbid(unsafe_code)]

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Descriptor<V, C> {
    pub enumerable: bool,
    pub configurable: bool,
    pub kind: Property<V, C>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Property<V, C> {
    Data { value: V, writable: bool },
    Accessor { get: Option<C>, set: Option<C> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Patch<V, C> {
    pub enumerable: Option<bool>,
    pub configurable: Option<bool>,
    pub kind: PatchKind<V, C>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PatchKind<V, C> {
    Generic,
    Data {
        value: Option<V>,
        writable: Option<bool>,
    },
    Accessor {
        get: Option<Option<C>>,
        set: Option<Option<C>>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change<V, C> {
    Rejected,
    Unchanged,
    Replace(Descriptor<V, C>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Integrity {
    Sealed,
    Frozen,
}

// req: DESC-SAME-1
pub fn same_number(left: f64, right: f64) -> bool {
    left.to_bits() == right.to_bits() || (left.is_nan() && right.is_nan())
}

pub fn define<V: Clone, C: Clone + Eq>(
    current: Option<&Descriptor<V, C>>,
    extensible: bool,
    patch: &Patch<V, C>,
    undefined: &V,
    same_value: impl Fn(&V, &V) -> bool,
) -> Change<V, C> {
    // req: DESC-NEW-1
    if current.is_none() && !extensible {
        return Change::Rejected;
    }

    let enumerable = patch
        .enumerable
        .unwrap_or_else(|| current.is_some_and(|old| old.enumerable));
    let configurable = patch
        .configurable
        .unwrap_or_else(|| current.is_some_and(|old| old.configurable));
    let fixed = current.is_some_and(|old| !old.configurable);

    // req: DESC-COMMON-1
    if fixed && (configurable || current.is_some_and(|old| enumerable != old.enumerable)) {
        return Change::Rejected;
    }

    let old_kind = current.map(|old| &old.kind);
    // req: DESC-KIND-1
    let (kind, same_kind) = match (&patch.kind, old_kind) {
        (
            PatchKind::Generic
            | PatchKind::Data {
                value: None,
                writable: None,
            }
            | PatchKind::Accessor {
                get: None,
                set: None,
            },
            old,
        ) => (
            old.map_or(
                Property::Data {
                    value: undefined,
                    writable: false,
                },
                |kind| match kind {
                    Property::Data { value, writable } => Property::Data {
                        value,
                        writable: *writable,
                    },
                    Property::Accessor { get, set } => Property::Accessor {
                        get: get.as_ref(),
                        set: set.as_ref(),
                    },
                },
            ),
            old.is_some(),
        ),
        (
            PatchKind::Data { value, writable },
            Some(Property::Data {
                value: old_value,
                writable: old_writable,
            }),
        ) => {
            let same = value
                .as_ref()
                .is_none_or(|value| same_value(value, old_value));
            let writable = writable.unwrap_or(*old_writable);
            // req: DESC-DATA-1
            if fixed && !old_writable && (writable || !same) {
                return Change::Rejected;
            }
            (
                Property::Data {
                    value: value.as_ref().unwrap_or(old_value),
                    writable,
                },
                same && writable == *old_writable,
            )
        }
        (
            PatchKind::Accessor { get, set },
            Some(Property::Accessor {
                get: old_get,
                set: old_set,
            }),
        ) => {
            let get = get.as_ref().unwrap_or(old_get);
            let set = set.as_ref().unwrap_or(old_set);
            let same = get == old_get && set == old_set;
            // req: DESC-ACCESS-1
            if fixed && !same {
                return Change::Rejected;
            }
            (
                Property::Accessor {
                    get: get.as_ref(),
                    set: set.as_ref(),
                },
                same,
            )
        }
        // req: DESC-KIND-1
        _ if fixed => return Change::Rejected,
        // req: DESC-NEW-1, DESC-KIND-1
        (PatchKind::Data { value, writable }, _) => (
            Property::Data {
                value: value.as_ref().unwrap_or(undefined),
                writable: writable.unwrap_or(false),
            },
            false,
        ),
        (PatchKind::Accessor { get, set }, _) => (
            Property::Accessor {
                get: get.as_ref().and_then(Option::as_ref),
                set: set.as_ref().and_then(Option::as_ref),
            },
            false,
        ),
    };

    // req: DESC-RESULT-1
    if same_kind
        && current
            .is_some_and(|old| enumerable == old.enumerable && configurable == old.configurable)
    {
        return Change::Unchanged;
    }
    Change::Replace(Descriptor {
        enumerable,
        configurable,
        kind: match kind {
            Property::Data { value, writable } => Property::Data {
                value: value.clone(),
                writable,
            },
            Property::Accessor { get, set } => Property::Accessor {
                get: get.cloned(),
                set: set.cloned(),
            },
        },
    })
}

// req: DESC-DELETE-1
pub fn can_delete<V, C>(current: Option<&Descriptor<V, C>>) -> bool {
    current.is_none_or(|old| old.configurable)
}

// req: DESC-SEAL-1
pub fn set_ordinary_integrity<'a, V: 'a, C: 'a>(
    extensible: &mut bool,
    own: impl IntoIterator<Item = &'a mut Descriptor<V, C>>,
    level: Integrity,
) -> bool {
    let mut changed = std::mem::replace(extensible, false);
    for descriptor in own {
        changed |= std::mem::replace(&mut descriptor.configurable, false);
        if level == Integrity::Frozen
            && let Property::Data { writable, .. } = &mut descriptor.kind
        {
            changed |= std::mem::replace(writable, false);
        }
    }
    changed
}

// req: DESC-TEST-1
pub fn has_ordinary_integrity<'a, V: 'a, C: 'a>(
    extensible: bool,
    own: impl IntoIterator<Item = &'a Descriptor<V, C>>,
    level: Integrity,
) -> bool {
    !extensible
        && own.into_iter().all(|descriptor| {
            !descriptor.configurable
                && (level == Integrity::Sealed
                    || !matches!(descriptor.kind, Property::Data { writable: true, .. }))
        })
}
