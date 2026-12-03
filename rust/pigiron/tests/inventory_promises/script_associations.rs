use super::*;
use pigiron::{
    sqlite::{classify_point, PointRole},
    store::StoreErrorKind,
};
use pigiron_promise_jobs::{CompartmentId, ScriptId};

const SCRIPT_PREFIX: &[u8] = b"script-job-script/";

#[test]
fn reopened_guest_script_association_checks_the_guest_grant_namespace() {
    const CHILD: &str = "Promise.resolve(5).then(value => { globalThis.answer = value; });";
    let scratch = Scratch::new();
    let path = scratch.0.join("store.sqlite");
    let writer = SqliteStore::open(&path).unwrap();
    let mut group = writer.begin(None).unwrap();
    create_object_methods_compartment(&mut group, 1, &[]).unwrap();
    guest(&mut group, "globalThis.child = new Compartment();");
    let artifact = compile_artifact_for_profile(CHILD, PROFILE).unwrap();
    pigiron::vm::admit_guest_compartment(&mut group, 1, "child", &artifact).unwrap();
    guest(&mut group, &format!("child.evaluate('{CHILD}');"));
    assert!(matches!(
        group.commit(
            NextHead {
                revision: REVISION.into(),
                format_version: OBJECT_METHODS_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[]
        ),
        Publication::Committed(_)
    ));
    drop(writer);
    let reader = SqliteStore::open(path).unwrap();
    let mut points = inventory(&reader);
    let (association, home) = points
        .iter()
        .find_map(|(point, body)| {
            if point.space != Space::Execution || !point.key.starts_with(SCRIPT_PREFIX) {
                return None;
            }
            match classify_point(OBJECT_METHODS_FORMAT, point, body).unwrap() {
                PointRole::PromiseScriptAssociation { home, .. } => Some((point.clone(), home)),
                role => panic!("expected Script association, got {role:?}"),
            }
        })
        .unwrap();
    assert_ne!(home, CompartmentId(1));
    unreached(&points, &reach(&points), association.clone());

    let grant = points
        .keys()
        .find(|point| point.space == Space::Execution && point.key.starts_with(b"admit-guest:"))
        .cloned()
        .unwrap();
    assert!(grant
        .key
        .starts_with(&[b"admit-guest:".as_slice(), &home.0.to_be_bytes()].concat()));
    let body = points.remove(&grant).unwrap();
    points.insert(
        execution([b"admit:".as_slice(), &grant.key[b"admit-guest:".len()..]].concat()),
        body,
    );
    assert!(reach(&points).unresolved.contains(&&association));
}

#[test]
fn reopened_drained_script_association_has_valid_dependencies_and_no_root() {
    let scratch = Scratch::new();
    let (reader, [_pending]) = checkpoint(
        &scratch,
        r#"
        'use strict';
        (function () {
            const pending = new Promise(() => {});
            async function hold() { await pending; return 42; }
            hold();
            Promise.resolve(7).then(value => { globalThis.delivered = value; });
            return [pending];
        })();
        "#,
        &[0],
    );
    let mut check = reader.begin(Some(REVISION)).unwrap();
    assert_eq!(
        guest(&mut check, "'use strict'; delivered === 7;"),
        Value::Bool(true)
    );
    check.discard().unwrap();

    let points = inventory(&reader);
    let mut associations = points.iter().filter(|(point, _)| {
        point.space == Space::Execution && point.key.starts_with(SCRIPT_PREFIX)
    });
    let (association, body) = associations.next().unwrap();
    assert!(associations.next().is_none());
    let artifact: [u8; 32] = body[..32].try_into().unwrap();
    let id = ScriptId(u64::from_be_bytes(
        association.key[SCRIPT_PREFIX.len()..].try_into().unwrap(),
    ));
    assert_ne!(id.0, 0);
    assert_eq!(
        classify_point(OBJECT_METHODS_FORMAT, association, body).unwrap(),
        PointRole::PromiseScriptAssociation {
            id,
            artifact,
            home: CompartmentId(1),
        }
    );
    let result = reach(&points);
    unreached(&points, &result, association.clone());
    let code = PointKey {
        space: Space::Code,
        key: artifact.to_vec(),
    };
    reached(&result, code.clone());
    let source = match classify_point(OBJECT_METHODS_FORMAT, &code, &points[&code]).unwrap() {
        PointRole::Artifact { source, .. } => source,
        role => panic!("expected artifact, got {role:?}"),
    };
    let grant = execution([b"admit:".as_slice(), &1_u64.to_be_bytes(), &source].concat());
    reached(&result, grant.clone());
    let frame = points
        .keys()
        .find(|point| {
            point.space == Space::Execution && point.key.starts_with(b"script-async-frame/")
        })
        .cloned()
        .unwrap();
    reached(&result, frame);

    for missing in [&code, &grant] {
        let mut altered = points.clone();
        altered.remove(missing).unwrap();
        let result = reach(&altered);
        assert!(result.unresolved.contains(&association));
        assert!(!result.reached.contains(&association));
    }
    let mut wrong_grant = points.clone();
    wrong_grant.insert(grant, vec![0xa5; 32]);
    assert!(reach(&wrong_grant).unresolved.contains(&association));

    let mut wrong_home = points.clone();
    wrong_home.get_mut(association).unwrap()[32..].copy_from_slice(&0_u64.to_be_bytes());
    assert!(matches!(
        classify_point(OBJECT_METHODS_FORMAT, association, &wrong_home[association]).unwrap(),
        PointRole::PromiseScriptAssociation {
            home: CompartmentId(0),
            ..
        }
    ));
    let result = reach(&wrong_home);
    assert!(result.unresolved.contains(&association));
    reached(&result, code.clone());

    let mut short_floor = points.clone();
    short_floor.insert(
        PointKey {
            space: Space::Allocation,
            key: b"script-promise".to_vec(),
        },
        (id.0 - 1).to_be_bytes().to_vec(),
    );
    assert!(reach(&short_floor).unresolved.contains(&association));

    let zero_id = execution([SCRIPT_PREFIX, &0_u64.to_be_bytes()].concat());
    let short_key = execution([SCRIPT_PREFIX, &[1][..]].concat());
    let mut long_body = body.clone();
    long_body.push(0);
    for (point, record) in [
        (&zero_id, body.as_slice()),
        (&short_key, body.as_slice()),
        (association, &body[..39]),
        (association, long_body.as_slice()),
    ] {
        assert!(matches!(
            classify_point(OBJECT_METHODS_FORMAT, point, record),
            Err(error) if error.kind == StoreErrorKind::Corrupt
        ));
    }
    let mut corrupt_code = points.clone();
    corrupt_code.insert(code, vec![0; 32]);
    assert!(matches!(
        classify_reachability(
            OBJECT_METHODS_FORMAT,
            corrupt_code.iter().map(|(key, body)| (key, body.as_slice())),
        ),
        Err(error) if error.kind == StoreErrorKind::Corrupt
    ));
}
