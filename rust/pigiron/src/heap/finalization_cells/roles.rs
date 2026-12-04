//! Selected weak endpoint roles for native format 68.

use crate::{
    compiler::ScriptProfile,
    store::{PointKey, Space, StoreError, StoreGroup},
};

use crate::heap::{
    compartment_key, corrupt, decode_admitted_object, object_key,
    promise::endowment_home_key,
    symbol::{self, SymbolKind, SymbolMeta, SYMBOL_META_BYTES},
    u64_record, weak, Native, Object, ObjectId, Value, OBJECT_ALLOCATION_KEY,
};

const PROFILE: ScriptProfile = ScriptProfile::FinalizationRegistry68;

fn required(
    group: &mut impl StoreGroup,
    key: &PointKey,
    width: usize,
    missing: &'static str,
) -> Result<Vec<u8>, StoreError> {
    group
        .read_bounded(key, width)?
        .ok_or_else(|| corrupt(missing))
}

fn require_issued(
    group: &mut impl StoreGroup,
    key: &PointKey,
    identity: u64,
) -> Result<(), StoreError> {
    let frontier = required(
        group,
        key,
        size_of::<u64>(),
        "missing finalization identity allocation frontier",
    )?;
    if identity == 0 || identity > u64_record(&frontier)? {
        return Err(corrupt("unissued finalization identity"));
    }
    Ok(())
}

fn object_header(group: &mut impl StoreGroup, id: ObjectId) -> Result<Object, StoreError> {
    let allocation = PointKey {
        space: Space::Allocation,
        key: OBJECT_ALLOCATION_KEY.to_vec(),
    };
    require_issued(group, &allocation, u64::from_be_bytes(id.to_bytes()))?;
    let header = required(
        group,
        &object_key(id, 1),
        pigiron_proxy_record::MAX_RECORD_BYTES,
        "missing finalization identity object header",
    )?;
    decode_admitted_object(&header, PROFILE)
}

pub(super) fn check_identity<G: StoreGroup>(group: &mut G, bytes: &[u8]) -> Result<(), StoreError> {
    match weak::decode_key(PROFILE, bytes)? {
        Value::Object(id) => {
            if matches!(object_header(group, id)?, Object::DerivedScope) {
                return Err(corrupt("private scope in finalization identity"));
            }
        }
        Value::DynamicSymbol(id) => {
            require_issued(group, &symbol::counter_key(), id.get())?;
            let meta = required(
                group,
                &symbol::symbol_metadata_key(id),
                SYMBOL_META_BYTES,
                "missing finalization identity Symbol metadata",
            )?;
            if SymbolMeta::decode(&meta)?.kind == SymbolKind::Registered {
                return Err(corrupt("registered Symbol in finalization identity"));
            }
        }
        Value::Native(Native::ByteOut { identity, tag }) => {
            if !matches!(object_header(group, identity)?, Object::Function) {
                return Err(corrupt("invalid finalization ByteOut identity"));
            }
            let home = required(
                group,
                &endowment_home_key(identity, tag),
                size_of::<u64>(),
                "missing finalization ByteOut authority",
            )?;
            let global = required(
                group,
                &compartment_key(u64_record(&home)?),
                size_of::<u64>(),
                "missing finalization ByteOut compartment",
            )?;
            if !matches!(
                object_header(group, ObjectId::read(&global)?)?,
                Object::Ordinary
            ) {
                return Err(corrupt("invalid finalization ByteOut compartment global"));
            }
        }
        // The weak-key decoder already checks canonical v34 manifest membership.
        Value::Native(_) | Value::Symbol(_) => {}
        _ => unreachable!("decoded weak identity"),
    }
    Ok(())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::{
        heap::{encode_value, test_trace::Traced, DynamicSymbolId},
        store::{Change, MemoryStore, Store, StoreErrorKind},
    };

    fn id(number: u64) -> ObjectId {
        ObjectId::from_bytes(number.to_be_bytes())
    }

    fn symbol_id(number: u64) -> DynamicSymbolId {
        DynamicSymbolId::read(&number.to_be_bytes()).unwrap()
    }

    #[test]
    fn selected_weak_roles_validate_bounded_headers_and_fixed_symbol_metadata() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        group.select_finalization_cells_format().unwrap();
        let allocation = PointKey {
            space: Space::Allocation,
            key: OBJECT_ALLOCATION_KEY.to_vec(),
        };
        let present = symbol_metadata(1);
        group
            .stage_group(&[
                Change::Put(allocation.clone(), 4u64.to_be_bytes().to_vec()),
                Change::Put(object_key(id(1), 1), Object::Ordinary.encode()),
                Change::Put(object_key(id(2), 1), Object::DerivedScope.encode()),
                Change::Put(object_key(id(4), 1), vec![1, 0]),
                Change::Put(object_key(id(5), 1), Object::Ordinary.encode()),
                Change::Put(symbol::counter_key(), 3u64.to_be_bytes().to_vec()),
                Change::Put(present.clone(), vec![1, 0, 1, 0, 0]),
                Change::Put(symbol_metadata(2), vec![2, 0, 0, 0, 0]),
                Change::Put(symbol_metadata(4), vec![0, 0, 0, 0, 0]),
            ])
            .unwrap();

        let mut group = Traced::new(group);
        check_identity(&mut group, &encode_value(&Value::Object(id(1)))).unwrap();
        assert_eq!(
            group.reads,
            [
                (allocation, size_of::<u64>()),
                (object_key(id(1), 1), pigiron_proxy_record::MAX_RECORD_BYTES),
            ]
        );
        group.reset();
        check_identity(
            &mut group,
            &encode_value(&Value::DynamicSymbol(symbol_id(1))),
        )
        .unwrap();
        assert_eq!(
            group.reads,
            [
                (symbol::counter_key(), size_of::<u64>()),
                (present, SYMBOL_META_BYTES)
            ]
        );
        for value in [
            Value::Object(id(2)),
            Value::Object(id(3)),
            Value::Object(id(4)),
            Value::Object(id(5)),
            Value::DynamicSymbol(symbol_id(2)),
            Value::DynamicSymbol(symbol_id(3)),
            Value::DynamicSymbol(symbol_id(4)),
        ] {
            assert_eq!(
                check_identity(&mut group, &encode_value(&value))
                    .unwrap_err()
                    .kind,
                StoreErrorKind::Corrupt
            );
        }
    }

    fn symbol_metadata(number: u64) -> PointKey {
        symbol::symbol_metadata_key(symbol_id(number))
    }

    #[test]
    fn selected_native_roles_check_v34_membership_and_byteout_operation_authority() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        group.select_finalization_cells_format().unwrap();
        group
            .stage_group(&[
                Change::Put(
                    PointKey {
                        space: Space::Allocation,
                        key: OBJECT_ALLOCATION_KEY.to_vec(),
                    },
                    4u64.to_be_bytes().to_vec(),
                ),
                Change::Put(object_key(id(1), 1), Object::Function.encode()),
                Change::Put(object_key(id(2), 1), Object::Ordinary.encode()),
                Change::Put(object_key(id(3), 1), Object::Function.encode()),
                Change::Put(compartment_key(0), id(2).to_bytes().to_vec()),
                Change::Put(compartment_key(1), id(3).to_bytes().to_vec()),
                Change::Put(endowment_home_key(id(1), 7), 0u64.to_be_bytes().to_vec()),
                Change::Put(endowment_home_key(id(1), 8), 1u64.to_be_bytes().to_vec()),
                Change::Put(endowment_home_key(id(1), 9), 2u64.to_be_bytes().to_vec()),
                Change::Put(endowment_home_key(id(2), 7), 0u64.to_be_bytes().to_vec()),
            ])
            .unwrap();
        let mut group = Traced::new(group);

        for bytes in [
            b"\x07\x11FinalizationRegistry".as_slice(),
            b"\x07\x11FinalizationRegistry.prototype",
            b"\x07\x11FinalizationRegistry.prototype.register",
            b"\x07\x11FinalizationRegistry.prototype.unregister",
            b"\x0biterator",
        ] {
            check_identity(&mut group, bytes).unwrap();
        }
        assert!(group.reads.is_empty());
        assert!(
            check_identity(&mut group, b"\x07\x11FinalizationRegistry.prototype.clear").is_err()
        );

        let byteout =
            |identity, tag| encode_value(&Value::Native(Native::ByteOut { identity, tag }));
        check_identity(&mut group, &byteout(id(1), 7)).unwrap();
        for (identity, tag) in [(id(1), 6), (id(1), 8), (id(1), 9), (id(2), 7)] {
            assert_eq!(
                check_identity(&mut group, &byteout(identity, tag))
                    .unwrap_err()
                    .kind,
                StoreErrorKind::Corrupt
            );
        }
    }
}
