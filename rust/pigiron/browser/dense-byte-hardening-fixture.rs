//! Bounded guest publications before a fresh-process IndexedDB hardening delivery.

use super::*;

const ALLOCATE: &str = "
    const view = new Uint8Array(104857600);
    const original = view;
    const alias = new Uint8Array(view.buffer, 0, 1);
    view.child = { nested: { mark: 7 } };
    let start = 0;
";
// Publish 1,024 backing pages at a time to stay within the existing transport limit.
const POPULATE: &str = "
    {
        const end = start + 4194304;
        for (; start < end; start += 4096) view[start] = 23;
    }
";
const HARDEN: &str = "harden(view);";
const VERIFY: &str = "
    const descriptor = Object.getOwnPropertyDescriptor(view, 'child');
    const valid = start === view.length && view.length === 104857600
        && harden(view) === original && alias.buffer === view.buffer
        && !Object.isExtensible(view) && Object.isFrozen(view.child)
        && Object.isFrozen(view.child.nested)
        && view.child.nested.mark === 7
        && descriptor.value === view.child && !descriptor.writable && !descriptor.configurable
        && alias[0] === 23 && view[4096] === 23 && view[104853504] === 23
        && view[104857599] === 0;
    view[0] = 77;
    if (!valid || alias[0] !== 77) view[0] = 99;
    emit(alias);
";

pub fn run(command: &str) -> Value {
    let store = BrowserStore::default();
    let profile = ScriptProfile::LargeByteViews50;
    match command {
        "denseByteSeed" => {
            let mut group = store.begin(None).unwrap();
            create_large_byte_views_compartment(
                &mut group,
                COMPARTMENT,
                &[Endowment {
                    name: "emit".into(),
                    tag: 7,
                }],
            )
            .unwrap();
            for source in [ALLOCATE, POPULATE, HARDEN, VERIFY] {
                let artifact = compile_artifact_for_profile(source, profile).unwrap();
                install_for_profile(&mut group, COMPARTMENT, &artifact, profile).unwrap();
            }
            let mut fuel = execute_with_budget(&mut group, ALLOCATE, 2_000_000).consumed;
            let mut revision = "allocated".to_owned();
            publish(group, &revision, LARGE_BYTE_VIEWS_FORMAT, &[]);
            for batch in 1..=25 {
                let mut group = store.begin(Some(&revision)).unwrap();
                fuel += execute_with_budget(&mut group, POPULATE, 200_000).consumed;
                revision = format!("populated-{batch}");
                publish(group, &revision, LARGE_BYTE_VIEWS_FORMAT, &[]);
            }
            json!({"consumed": fuel, "state": inspect(&store, &[])})
        }
        "denseByteHarden" => {
            let mut group = store.begin(Some("populated-25")).unwrap();
            let fuel = execute(&mut group, HARDEN);
            publish(group, "hardened", LARGE_BYTE_VIEWS_FORMAT, &[]);
            json!({"fuel": fuel_json(fuel), "state": inspect(&store, &[])})
        }
        "denseByteVerify" => {
            let mut group = store.begin(Some("hardened")).unwrap();
            let fuel = execute(&mut group, VERIFY);
            publish(group, "verified", LARGE_BYTE_VIEWS_FORMAT, &[]);
            json!({"fuel": fuel_json(fuel), "state": inspect(&store, &["verified"])})
        }
        _ => unreachable!("unrecognized dense byte view fixture command"),
    }
}
