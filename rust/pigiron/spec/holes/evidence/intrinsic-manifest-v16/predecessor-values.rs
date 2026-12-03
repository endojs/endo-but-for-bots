use pigiron_intrinsic_manifest_v15::{initial_globals, object, objects, GlobalValue, Property, Value};

fn main() {
    let mut descriptors = 0;
    let mut descriptor_strings = 0;
    let mut global_strings = 0;
    for id in objects() {
        for descriptor in object(*id).own {
            descriptors += 1;
            assert!(!descriptor.enumerable, "{id:?}: {descriptor:?}");
            if let Property::Data { value: Value::String(value), .. } = descriptor.property {
                assert_eq!(value.trim(), value, "{id:?}: {descriptor:?}");
                descriptor_strings += 1;
            }
        }
    }
    for global in initial_globals() {
        if let GlobalValue::Static(Value::String(value)) = global.value {
            assert_eq!(value.trim(), value, "{global:?}");
            global_strings += 1;
        }
    }
    println!("{} {} {} {} {}", objects().len(), descriptors, descriptor_strings, initial_globals().len(), global_strings);
}
