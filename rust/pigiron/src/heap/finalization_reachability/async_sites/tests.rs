use crate::{
    compiler::ScriptProfile,
    heap::finalization_reachability::async_frames,
    program_wire::{compile_artifact_for_profile, install_for_profile, load_for_profile},
    store::{
        finalization_inventory::{Budget, FinalizationInventorySource, InventoryResult},
        MemoryStore, Store, StoreErrorKind,
    },
    vm::{
        create_finalization_cells_compartment, provision_cleanup_trial, run_delivery,
        DeliveryProgress,
    },
};

use super::*;

type Rows = Vec<(PointKey, Vec<u8>)>;

fn guest_rows(registration_profile: RegistrationProfile) -> Rows {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    match registration_profile {
        RegistrationProfile::Active => {
            create_finalization_cells_compartment(&mut group, 0, &[]).unwrap();
        }
        RegistrationProfile::Cleanup => {
            group.select_cleanup_trial().unwrap();
            provision_cleanup_trial(&mut group, 0, &[]).unwrap();
        }
    }
    let profile = registration_profile.script();
    let script = r#"
        const waiting = new Promise(() => {});
        const kept = {};
        function capture(value) {
            return async () => { try { return value; } finally { await waiting; } };
        }
        const fn = capture(kept);
        fn();
        const home = { async method() { return await waiting; } };
        home.method();
        class Example { async method() { return await waiting; } }
        new Example().method();
        async function close() {
            const stream = {
                [Symbol.asyncIterator]() { return this; },
                next() { return Promise.resolve({ done: false, value: 1 }); },
                return() { return waiting; }
            };
            for await (const value of stream) break;
        }
        close();
    "#;
    let artifact = compile_artifact_for_profile(script, profile).unwrap();
    install_for_profile(&mut group, 0, &artifact, profile).unwrap();
    let result = run_delivery(&mut group, 0, script, 300_000).unwrap();
    assert!(
        matches!(result, DeliveryProgress::Quiescent { .. }),
        "{result:?}"
    );

    let source = group.registration_inventory().unwrap();
    let budget = Budget {
        record_operations: 32,
        logical_bytes: 1_048_640,
    };
    let mut after = None;
    let mut rows = Vec::new();
    loop {
        match source.next_point(after.as_ref(), budget).outcome.unwrap() {
            InventoryResult::Point { cursor, value } => {
                rows.push((cursor.key().clone(), value));
                after = Some(cursor);
            }
            InventoryResult::Exhausted => return rows,
            InventoryResult::Deferred => panic!("guest fixture should fit allowance"),
        }
    }
}

fn frame_headers(rows: &Rows) -> Vec<(u64, SuspendedHeader)> {
    rows.iter()
        .filter_map(
            |(key, record)| match async_frames::decode_point(key, record).unwrap() {
                Some(async_frames::Role::Frame {
                    continuation,
                    header,
                }) => Some((continuation.0, header)),
                _ => None,
            },
        )
        .collect()
}

fn program(rows: &Rows, header: SuspendedHeader, profile: RegistrationProfile) -> ScriptProgram {
    let (_, bytes) = rows
        .iter()
        .find(|(key, _)| key.space == Space::Code && key.key == header.artifact)
        .unwrap();
    load_for_profile(bytes, profile.script()).unwrap()
}

fn assert_corrupt(result: Result<VerifiedSite<'_>, StoreError>) {
    assert_eq!(result.err().unwrap().kind, StoreErrorKind::Corrupt);
}

#[test]
fn guest_plain_arrow_class_method_and_iterator_close_match_verified_sites() {
    assert_guest_sites(RegistrationProfile::Active);
}

#[test]
fn cleanup_guest_plain_arrow_class_method_and_iterator_close_match_verified_sites() {
    assert_guest_sites(RegistrationProfile::Cleanup);
}

fn assert_guest_sites(profile: RegistrationProfile) {
    let rows = guest_rows(profile);
    let frames = frame_headers(&rows);
    assert_eq!(frames.len(), 4);
    let mut image = Image::for_profile(profile);
    for (key, record) in &rows {
        image.observe(key, record).unwrap();
    }

    let mut captures = 0;
    let mut methods = 0;
    let mut class_methods = 0;
    let mut closes = 0;
    for (continuation, header) in frames {
        let code = program(&rows, header, profile);
        let verified = image.verify(continuation, header, &code).unwrap();
        let entry = &code.functions()[header.function as usize - 1];
        assert_eq!(verified.site.operand_count, header.operand_count as usize);
        if entry.is_arrow {
            assert!(!verified.captured_scopes.is_empty());
            assert_eq!(header.pending_count, Some(1));
            captures += 1;
        }
        methods += usize::from(entry.method.is_some());
        class_methods += usize::from(entry.class_role == Some(ClassRole::Member));
        match verified.mode {
            AsyncResumeMode::Await => {}
            AsyncResumeMode::Close { .. } => closes += 1,
            AsyncResumeMode::Step => panic!("fixture only suspends on ordinary await or close"),
        }
    }
    assert_eq!((captures, methods, class_methods, closes), (1, 2, 1, 1));
}

#[test]
fn wrong_code_scope_coordinates_dimensions_or_close_selector_fail() {
    let rows = guest_rows(RegistrationProfile::Active);
    let frames = frame_headers(&rows);
    let (continuation, header) = frames
        .iter()
        .copied()
        .find(|(_, header)| header.await_offset >> 31 != 0)
        .unwrap();
    let code = program(&rows, header, RegistrationProfile::Active);
    let mut complete = Image::default();
    let mut missing_close = Image::default();
    let mut wrong_close = Image::default();
    let mut no_callee = Image::default();
    for (key, record) in &rows {
        complete.observe(key, record).unwrap();
        if key.space == Space::Execution && key.key.starts_with(ASYNC_CLOSE_PREFIX) {
            let mut record = record.clone();
            record[..4].copy_from_slice(&u32::MAX.to_be_bytes());
            wrong_close.observe(key, &record).unwrap();
        } else {
            missing_close.observe(key, record).unwrap();
            wrong_close.observe(key, record).unwrap();
        }
        if key != &crate::heap::object_key(header.callee, 1) {
            no_callee.observe(key, record).unwrap();
        }
    }
    assert!(complete.verify(continuation, header, &code).is_ok());
    assert_corrupt(missing_close.verify(continuation, header, &code));
    assert_corrupt(wrong_close.verify(continuation, header, &code));
    assert_corrupt(no_callee.verify(continuation, header, &code));
    let wrong_profile_artifact =
        compile_artifact_for_profile("0;", ScriptProfile::WeakCollections67).unwrap();
    let wrong_profile = load_for_profile(
        wrong_profile_artifact.bytes(),
        ScriptProfile::WeakCollections67,
    )
    .unwrap();
    assert_corrupt(complete.verify(continuation, header, &wrong_profile));
    let wrong_code_artifact = compile_artifact_for_profile("0;", PROFILE).unwrap();
    let wrong_code = load_for_profile(wrong_code_artifact.bytes(), PROFILE).unwrap();
    assert_corrupt(complete.verify(continuation, header, &wrong_code));
    for changed in [
        SuspendedHeader {
            function: 0,
            ..header
        },
        SuspendedHeader {
            function: u32::MAX,
            ..header
        },
        SuspendedHeader {
            home: pigiron_promise_jobs::CompartmentId(1),
            ..header
        },
        SuspendedHeader {
            global: header.callee,
            ..header
        },
        SuspendedHeader {
            await_offset: header.await_offset ^ (1 << 31),
            ..header
        },
        SuspendedHeader {
            scope_count: header.scope_count + 1,
            ..header
        },
        SuspendedHeader {
            saved_completion_count: header.saved_completion_count + 1,
            ..header
        },
        SuspendedHeader {
            class_count: None,
            ..header
        },
    ] {
        assert_corrupt(complete.verify(continuation, changed, &code));
    }
}

#[test]
fn cleanup_sites_require_both_the_cleanup_tuple_and_the_frame_artifact() {
    let cleanup = RegistrationProfile::Cleanup;
    let script = "async function wait() { await 1; }";
    let cleanup_artifact = compile_artifact_for_profile(script, cleanup.script()).unwrap();
    let cleanup_code = load_for_profile(cleanup_artifact.bytes(), cleanup.script()).unwrap();
    let active_artifact = compile_artifact_for_profile(script, PROFILE).unwrap();
    let active_code = load_for_profile(active_artifact.bytes(), PROFILE).unwrap();

    let image = Image::for_profile(cleanup);
    image
        .check_code(cleanup_artifact.identity(), &cleanup_code)
        .unwrap();
    for (artifact, program) in [
        (active_artifact.identity(), &active_code),
        (active_artifact.identity(), &cleanup_code),
    ] {
        assert_eq!(
            image.check_code(artifact, program).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
    }
    assert_eq!(
        Image::default()
            .check_code(cleanup_artifact.identity(), &cleanup_code)
            .unwrap_err()
            .kind,
        StoreErrorKind::Corrupt
    );
}
