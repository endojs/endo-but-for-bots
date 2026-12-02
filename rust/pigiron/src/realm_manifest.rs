//! Profile-specific admission and lookup for the generated intrinsic manifests.

use pigiron_intrinsic_manifest::{self as manifest, v2, Global, Id, Object, OwnProperty, SymbolId};

#[derive(Clone, Copy)]
pub(crate) enum RealmManifest {
    V1,
    V2,
}

impl RealmManifest {
    pub(crate) fn intrinsic(self, name: &str) -> Option<Id> {
        match self {
            Self::V1 => manifest::intrinsic(name),
            Self::V2 => v2::intrinsic(name),
        }
    }

    pub(crate) fn symbol(self, name: &str) -> Option<SymbolId> {
        match self {
            Self::V1 => manifest::symbol(name),
            Self::V2 => v2::symbol(name),
        }
    }

    pub(crate) fn object(self, id: Id) -> Option<&'static Object> {
        let id = self.intrinsic(id.name())?;
        Some(match self {
            Self::V1 => manifest::object(id),
            Self::V2 => v2::object(id),
        })
    }

    pub(crate) fn own_string(self, id: Id, key: &[u16]) -> Option<&'static OwnProperty> {
        match self {
            Self::V1 => manifest::own_string(id, key),
            Self::V2 => v2::own_string(id, key),
        }
    }

    pub(crate) fn own_symbol(self, id: Id, key: SymbolId) -> Option<&'static OwnProperty> {
        match self {
            Self::V1 => manifest::own_symbol(id, key),
            Self::V2 => v2::own_symbol(id, key),
        }
    }

    pub(crate) fn initial_globals(self) -> &'static [Global] {
        match self {
            Self::V1 => manifest::initial_globals(),
            Self::V2 => v2::initial_globals(),
        }
    }

    pub(crate) fn is_protected(self, name: &[u16]) -> bool {
        match self {
            Self::V1 => manifest::is_protected(name),
            Self::V2 => v2::is_protected(name),
        }
    }
}
