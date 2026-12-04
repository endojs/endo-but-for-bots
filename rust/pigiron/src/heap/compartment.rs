//! Bindings-profile brands for guest Compartment instances and constructors.

use super::{corrupt, object_key, u64_record, Heap, ObjectId, ObjectKind};
use crate::store::{Change, PointKey, Space, StoreError, StoreGroup};

pub(super) const RECEIVER: u8 = 14;
pub(super) const CONSTRUCTOR: u8 = 15;
const VERSION: u8 = 1;

pub(super) fn check_constructor_marker(
    record: Option<&[u8]>,
    is_function: impl FnOnce() -> Result<bool, StoreError>,
) -> Result<bool, StoreError> {
    match record {
        None => Ok(false),
        Some([VERSION]) if is_function()? => Ok(true),
        _ => Err(corrupt("invalid compartment constructor marker")),
    }
}

pub(crate) fn compartment_key(compartment: u64) -> PointKey {
    PointKey {
        space: Space::Root,
        key: [b"script-global/".as_slice(), &compartment.to_be_bytes()].concat(),
    }
}

pub(crate) fn guest_key(compartment: u64) -> PointKey {
    PointKey {
        space: Space::Root,
        key: [b"script-guest/".as_slice(), &compartment.to_be_bytes()].concat(),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct GuestCompartment {
    pub(crate) id: u64,
    pub(crate) global: ObjectId,
}

impl GuestCompartment {
    fn encode(self) -> Vec<u8> {
        let mut bytes = vec![VERSION];
        bytes.extend(self.id.to_be_bytes());
        bytes.extend(self.global.to_bytes());
        bytes
    }

    pub(super) fn decode(bytes: &[u8]) -> Result<Self, StoreError> {
        if bytes.len() != 17 || bytes[0] != VERSION {
            return Err(corrupt("invalid guest compartment record"));
        }
        let id = u64_record(&bytes[1..9])?;
        if id == 0 {
            return Err(corrupt("zero guest compartment number"));
        }
        let global = ObjectId::read(&bytes[9..])?;
        Ok(Self { id, global })
    }
}

impl<G: StoreGroup> Heap<'_, G> {
    pub(crate) fn install_compartment_receiver(
        &mut self,
        receiver: ObjectId,
        compartment: GuestCompartment,
        mut indexes: Vec<Change>,
    ) -> Result<(), StoreError> {
        if !self.is_bindings_format() || self.kind(receiver)? != ObjectKind::Ordinary {
            return Err(corrupt("invalid guest compartment receiver"));
        }
        indexes.push(Change::Put(
            object_key(receiver, RECEIVER),
            compartment.encode(),
        ));
        self.stage(&indexes)
    }

    pub(crate) fn read_compartment_receiver(
        &mut self,
        receiver: ObjectId,
    ) -> Result<Option<GuestCompartment>, StoreError> {
        if !self.is_bindings_format() {
            return Ok(None);
        }
        let Some(bytes) = self
            .group
            .read_bounded(&object_key(receiver, RECEIVER), 17)?
        else {
            return Ok(None);
        };
        let record = GuestCompartment::decode(&bytes)?;
        if receiver == record.global
            || self.kind(receiver)? != ObjectKind::Ordinary
            || self.kind(record.global)? != ObjectKind::Ordinary
        {
            return Err(corrupt("invalid guest compartment object kind or identity"));
        }
        Ok(Some(record))
    }

    pub(crate) fn install_compartment_constructor(
        &mut self,
        constructor: ObjectId,
    ) -> Result<(), StoreError> {
        if !self.is_bindings_format() || self.kind(constructor)? != ObjectKind::Function {
            return Err(corrupt("invalid compartment constructor"));
        }
        self.stage(&[Change::Put(
            object_key(constructor, CONSTRUCTOR),
            vec![VERSION],
        )])
    }

    pub(crate) fn is_compartment_constructor(
        &mut self,
        constructor: ObjectId,
    ) -> Result<bool, StoreError> {
        if !self.is_bindings_format() {
            return Ok(false);
        }
        if self.script_profile().has_object_methods() && self.is_method_function(constructor)? {
            return Ok(false);
        }
        let record = self
            .group
            .read_bounded(&object_key(constructor, CONSTRUCTOR), 1)?;
        check_constructor_marker(record.as_deref(), || {
            Ok(self.kind(constructor)? == ObjectKind::Function)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn receiver_records_have_fixed_width_and_canonical_fields() {
        let valid = GuestCompartment {
            id: u64::MAX,
            global: ObjectId::from_bytes(2_u64.to_be_bytes()),
        };
        let encoded = valid.encode();
        assert_eq!(GuestCompartment::decode(&encoded).unwrap(), valid);
        for len in 0..encoded.len() {
            assert!(GuestCompartment::decode(&encoded[..len]).is_err());
        }
        let mut wrong_version = encoded.clone();
        wrong_version[0] = 2;
        let mut zero_number = encoded.clone();
        zero_number[1..9].fill(0);
        let mut zero_global = encoded.clone();
        zero_global[9..].fill(0);
        let mut trailing = encoded;
        trailing.push(0);
        for invalid in [wrong_version, zero_number, zero_global, trailing] {
            assert!(GuestCompartment::decode(&invalid).is_err());
        }
    }
}
