use std::collections::BTreeMap;

use crate::{
    heap::{
        continuation::{GeneratorHeader, SuspensionId},
        finalization_reachability::{async_frames, async_sites, generator_slots, PROFILE},
        GeneratorStatus,
    },
    program_wire::{compile_artifact_for_profile, install_for_profile, load_for_profile},
    store::{
        finalization_inventory::{Budget, FinalizationInventorySource, InventoryResult},
        MemoryStore, PointKey, Space, Store, StoreErrorKind,
    },
    vm::{
        create_finalization_cells_compartment, run_delivery, verified_generator_site,
        DeliveryProgress,
    },
};

use super::*;

fn rows() -> Vec<(PointKey, Vec<u8>)> {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, 0, &[]).unwrap();
    let script = r#"
        const waiting = new Promise(() => {});
        const kept = {};
        function capture(value) {
            return async () => {
                const local = value;
                try { return local; } finally { await waiting; }
            };
        }
        capture(kept)();
        async function ordinaryLoop() {
            for await (const item of [waiting]) {}
        }
        ordinaryLoop();
        async function pattern() {
            const [item = await waiting] = [undefined, kept];
        }
        pattern();
        function* sync() { for (const item of [kept]) yield item; }
        sync().next();
        async function* asynchronous() { for (const item of [kept]) await waiting; }
        asynchronous().next();
    "#;
    let artifact = compile_artifact_for_profile(script, PROFILE).unwrap();
    install_for_profile(&mut group, 0, &artifact, PROFILE).unwrap();
    let completion = run_delivery(&mut group, 0, script, 400_000).unwrap();
    assert!(
        matches!(completion, DeliveryProgress::Quiescent { .. }),
        "{completion:?}"
    );
    let source = group.finalization_inventory().unwrap();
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
            InventoryResult::Deferred => panic!("fixture must fit inventory allowance"),
        }
    }
}

fn expect_corrupt(result: Result<(), StoreError>) {
    assert_eq!(result.unwrap_err().kind, StoreErrorKind::Corrupt);
}

#[test]
fn all_three_guest_frame_kinds_use_the_same_verified_slot_expectations() {
    let rows = rows();
    let (_, artifact) = rows
        .iter()
        .find(|(key, _)| key.space == Space::Code)
        .unwrap();
    let program = load_for_profile(artifact, PROFILE).unwrap();
    let mut sites = async_sites::Image::default();
    let mut slots = Vec::new();
    for (key, record) in &rows {
        if key.space == Space::Heap
            && key.key.starts_with(&[1])
            && record.as_slice() == [crate::heap::async_from_sync::OBJECT_TAG]
        {
            continue;
        }
        sites.observe(key, record).unwrap();
        if let Some(async_frames::Role::Slot {
            continuation,
            index,
            slot,
        }) = async_frames::decode_point(key, record).unwrap()
        {
            slots.push((
                SuspensionId::Async(continuation),
                index,
                Candidate::from_slot(&slot),
            ));
        }
        if let Some(generator_slots::Role::Slot { owner, index, slot }) =
            generator_slots::decode_point(key, record).unwrap()
        {
            slots.push((owner, index, Candidate::from_slot(&slot)));
        }
    }
    let mut ordinary = 0;
    let mut generators = 0;
    let mut async_generators = 0;
    let mut pending_frames = 0;
    let mut checked_patterns = 0;
    let mut checked_loops = 0;
    let mut checked_step = 0;
    for (key, record) in &rows {
        let (owner, layout, site, captures) = if let Some(async_frames::Role::Frame {
            continuation,
            header,
        }) =
            async_frames::decode_point(key, record).unwrap()
        {
            let verified = sites.verify(continuation.0, header, &program).unwrap();
            ordinary += 1;
            if matches!(
                verified.mode,
                crate::heap::continuation::AsyncResumeMode::Step
            ) {
                checked_step += 1;
            }
            (
                SuspensionId::Async(continuation),
                header.into(),
                verified.site,
                verified.captured_scopes,
            )
        } else if let Some(id) = key.key.strip_prefix(b"script-generator-frame/") {
            let owner = ObjectId::read(id).unwrap();
            let header = GeneratorHeader::decode(record, true).unwrap();
            let (site, delegated) = verified_generator_site(
                &program,
                header.function as usize,
                header.offset,
                GeneratorStatus::Yield,
            )
            .unwrap();
            assert!(!delegated);
            let layout = header
                .layout(site.operand_count, site.saved_completion_count)
                .unwrap();
            generators += 1;
            let captured = sites
                .check_generator(layout, &program, false, &site)
                .unwrap();
            (SuspensionId::Generator(owner), layout, site, captured)
        } else if let Some(id) = key.key.strip_prefix(b"script-async-generator-frame/") {
            let activation =
                pigiron_promise_jobs::ContinuationId(u64::from_be_bytes(id.try_into().unwrap()));
            let header = crate::heap::async_generators::FrameHeader::decode(record).unwrap();
            let site = program
                .async_generator_site_at_offset(
                    header.layout.function as usize,
                    header.layout.offset,
                    header.mode,
                )
                .unwrap();
            let layout = header
                .layout
                .layout(site.operand_count, site.saved_completion_count)
                .unwrap();
            async_generators += 1;
            let captured = sites
                .check_generator(layout, &program, true, &site)
                .unwrap();
            (
                SuspensionId::AsyncGenerator(activation),
                layout,
                site,
                captured,
            )
        } else {
            continue;
        };
        let function = &program.functions()[layout.function as usize - 1];
        let context = Context::new(layout, &site, function, captures).unwrap();
        let mut pending = BTreeMap::new();
        for &(_, index, candidate) in slots.iter().filter(|(id, _, _)| *id == owner) {
            context
                .verify(index, candidate)
                .unwrap_or_else(|error| panic!("{owner:?} slot {index} {candidate:?}: {error}"));
            match candidate {
                Candidate::Scope(Some(_)) => {
                    expect_corrupt(context.verify(index, Candidate::Scope(None)))
                }
                Candidate::Scope(None) => {
                    let object = ObjectId::from_bytes(1u64.to_be_bytes());
                    expect_corrupt(context.verify(index, Candidate::Scope(Some(object))));
                }
                Candidate::Pending(signature) => {
                    pending.insert(index, signature);
                    let mut crossed = signature;
                    crossed.region = usize::MAX;
                    expect_corrupt(context.verify(index, Candidate::Pending(crossed)));
                }
                Candidate::ForOf { offset, adapted } => {
                    checked_loops += 1;
                    expect_corrupt(context.verify(
                        index,
                        Candidate::ForOf {
                            offset: offset ^ 1,
                            adapted,
                        },
                    ));
                    if site
                        .active_loops
                        .iter()
                        .all(|loop_| loop_.kind == LoopKind::ForOf)
                    {
                        expect_corrupt(context.verify(
                            index,
                            Candidate::ForOf {
                                offset,
                                adapted: true,
                            },
                        ));
                    }
                }
                Candidate::Pattern { offset, done } => {
                    checked_patterns += 1;
                    expect_corrupt(context.verify(
                        index,
                        Candidate::Pattern {
                            offset: offset ^ 1,
                            done,
                        },
                    ));
                    let pattern = &site.active_patterns[index as usize];
                    if pattern.may_be_open != pattern.may_be_done {
                        expect_corrupt(context.verify(
                            index,
                            Candidate::Pattern {
                                offset,
                                done: !done,
                            },
                        ));
                    }
                }
                Candidate::Value(ValueEncoding::PresentOptional)
                    if index == 1
                        && matches!(function.ops.get(site.op_index), Some(Op::ForAwaitStep)) =>
                {
                    expect_corrupt(context.verify(1, Candidate::Value(ValueEncoding::Empty)));
                }
                Candidate::Value(ValueEncoding::PresentOptional)
                    if index >= 2 + layout.operand_count
                        && site.active_loops.iter().any(|loop_| {
                            loop_.completion_depth == (index - 2 - layout.operand_count) as usize
                        }) =>
                {
                    expect_corrupt(context.verify(index, Candidate::Value(ValueEncoding::Empty)));
                }
                _ => {}
            }
        }
        let signatures: Vec<_> = pending.into_values().collect();
        verify_pending(&site, &signatures).unwrap();
        if !signatures.is_empty() {
            pending_frames += 1;
            let mut illegal = signatures;
            illegal[0].target = Some(usize::MAX);
            expect_corrupt(verify_pending(&site, &illegal));
        }
    }
    assert_eq!((ordinary, generators, async_generators), (3, 1, 1));
    assert_eq!(pending_frames, 1);
    assert!(checked_patterns > 0);
    assert!(checked_loops >= 3);
    assert_eq!(checked_step, 1);
}
