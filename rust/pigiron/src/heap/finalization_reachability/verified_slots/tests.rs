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
        async function heritage() { return class Heritage extends (await waiting) {}; }
        heritage();
        function* member() { return class Builder { [yield 1]() {} }; }
        member().next();
        async function* asyncMember() { return class AsyncBuilder { [await waiting]() {} }; }
        asyncMember().next();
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
    let mut park_kinds = BTreeSet::new();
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
        assert_eq!(context.class_count() as usize, site.active_classes.len());
        if context.class_count() != 0 {
            let mut wrong_extent = layout;
            wrong_extent.class_count = Some(0);
            assert!(Context::new(wrong_extent, &site, function, captures).is_err());
            let mut invalid_site = site.clone();
            invalid_site.active_classes[0].scope_depth = 0;
            assert!(Context::new(layout, &invalid_site, function, captures).is_err());
            if !site.active_classes[0].preformation {
                let mut invalid_stage = site.clone();
                invalid_stage.active_classes[0].preformation = true;
                assert!(Context::new(layout, &invalid_stage, function, captures).is_err());
            }
            check_parked_class(&rows, &slots, owner, &context, layout);
            let kind = match owner {
                SuspensionId::Async(_) => 0,
                SuspensionId::Generator(_) => 1,
                SuspensionId::AsyncGenerator(_) => 2,
            };
            assert!(park_kinds.insert(kind));
        }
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
    assert_eq!((ordinary, generators, async_generators), (4, 2, 2));
    assert_eq!(park_kinds, BTreeSet::from([0, 1, 2]));
    assert_eq!(pending_frames, 1);
    assert!(checked_patterns > 0);
    assert!(checked_loops >= 3);
    assert_eq!(checked_step, 1);
}

fn check_parked_class(
    rows: &[(PointKey, Vec<u8>)],
    slots: &[(SuspensionId, u32, Candidate)],
    owner: SuspensionId,
    context: &Context,
    layout: FrameLayout,
) {
    use crate::heap::{
        classes::{class_builder_key, ClassBuilder},
        derived::{derived_heritage_key, SavedHeritage},
    };

    let lookup = |index| {
        slots.iter().find_map(|&(id, slot, candidate)| {
            (id == owner && slot == index && matches!(candidate, Candidate::Scope(_)))
                .then_some(candidate)
        })
    };
    let expected = context.expected_class(owner, 0, lookup).unwrap().unwrap();
    assert_eq!(expected.artifact, layout.artifact);
    assert_eq!(expected.function, layout.function);
    assert_eq!(expected.home, layout.home.0);
    assert_eq!(expected.global, layout.global);
    assert_eq!(expected.suspension_offset, layout.offset);
    assert_eq!(expected.owner.id, owner.word());
    assert_eq!(expected.captures.last(), Some(&expected.scope));
    assert!(expected.captures.len() >= 2);
    assert!(context
        .expected_class(owner, 1, |_| panic!("past extent"))
        .unwrap()
        .is_none());
    assert_eq!(
        context
            .expected_class(owner, 0, |index| (index != 0)
                .then(|| lookup(index))
                .flatten())
            .unwrap_err()
            .kind,
        StoreErrorKind::Corrupt
    );
    let key = if expected.layout.preformation {
        derived_heritage_key(expected.owner)
    } else {
        class_builder_key(expected.owner.kind, expected.owner.id, expected.owner.slot)
    };
    let (_, bytes) = rows
        .iter()
        .find(|(candidate, _)| *candidate == key)
        .unwrap();
    if expected.layout.preformation {
        let record = SavedHeritage::decode(bytes).unwrap();
        assert_eq!(record.opener, expected.layout.byte_offset);
        assert_eq!(record.scope, expected.scope);
        assert_eq!(expected.binding.as_deref(), Some("Heritage"));
    } else {
        let record = ClassBuilder::decode(bytes).unwrap();
        assert_eq!(record.opener, expected.layout.byte_offset);
        assert_eq!(record.next_member as usize, expected.layout.next_member);
    }
}
