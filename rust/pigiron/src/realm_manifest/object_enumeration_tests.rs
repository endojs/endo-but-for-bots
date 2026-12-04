use super::*;
use crate::compiler::ScriptProfile;

#[test]
fn object_enumeration_provider_matches_its_selected_manifest_after_warm_hits_and_misses() {
    let current = ScriptProfile::ObjectEnumeration63.manifest();
    let previous = ScriptProfile::Proxy62.manifest();
    let object = current.intrinsic("Object").unwrap();
    let entries = current.intrinsic("Object.entries").unwrap();
    let values = current.intrinsic("Object.values").unwrap();
    assert_ne!(entries, values);
    assert!(previous.object(entries).is_none());
    assert!(previous.object(values).is_none());

    let expected_keys = || {
        v30::object(v30::intrinsic("Object").unwrap())
            .own
            .iter()
            .map(|row| (row.key, row.enumerable))
    };
    let key: Vec<u16> = "entries".encode_utf16().collect();
    let protected: Vec<u16> = "Proxy".encode_utf16().collect();
    let symbol = current.symbol("iterator").unwrap();
    let boolean = current.intrinsic("Boolean.prototype").unwrap();
    for number in 0..4096 {
        let query = format!("miss-{number}");
        let units: Vec<u16> = query.encode_utf16().collect();
        assert!(current.intrinsic(&query).is_none());
        assert!(current.own_string(object, &units).is_none());
        assert!(!current.is_protected(&units));
        assert!(current.is_protected(&protected));
        assert!(current
            .object(object)
            .unwrap()
            .own_keys()
            .eq(expected_keys()));
        assert!(matches!(current.own_string(object, &key).unwrap().property,
            Property::Data { value: Value::Object(id), writable: false } if id == entries));
        assert!(current.own_symbol(object, symbol).is_none());
        assert_eq!(
            current.scalar_slot(boolean),
            Some(ScalarSlot::BooleanData(false))
        );
        assert_eq!(current.initial_globals().len(), 33);
    }
    for source in v30::objects() {
        let id = current.intrinsic(source.name()).unwrap();
        let source_row = v30::object(*source);
        let row = current.object(id).unwrap();
        assert_eq!(
            row.prototype.map(Id::name),
            source_row.prototype.map(v30::Id::name)
        );
        assert!(row
            .own_keys()
            .eq(source_row.own.iter().map(|v| (v.key, v.enumerable))));
        assert_eq!(current.scalar_slot(id), v30::scalar_slot(*source));
    }
}

#[test]
fn enumeration_names_are_portable_only_with_the_selected_manifest() {
    for name in ["Object.entries", "Object.values"] {
        let mut wire = vec![0x07, 0x11];
        wire.extend_from_slice(name.as_bytes());
        let decoded =
            crate::heap::decode_value_for_profile(&wire, ScriptProfile::ObjectEnumeration63)
                .unwrap();
        assert_eq!(crate::heap::encode_value(&decoded), wire);
        assert!(crate::heap::decode_value_for_profile(&wire, ScriptProfile::Proxy62).is_err());
        wire.push(0);
        assert!(
            crate::heap::decode_value_for_profile(&wire, ScriptProfile::ObjectEnumeration63)
                .is_err()
        );
    }
}
