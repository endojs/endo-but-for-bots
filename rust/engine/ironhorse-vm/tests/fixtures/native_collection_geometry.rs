use crate::gc::OBSERVED_COLLECTION_ROUNDS;

struct CollectionProbeBacking {
    arena: Backing,
    rows: Vec<successor::Row>,
    seeks: std::cell::RefCell<Vec<(u64, usize)>>,
}

impl PageSource for CollectionProbeBacking {
    fn slot_page(&self, page: u32) -> Vec<Slot> {
        self.arena.slot_page(page)
    }

    fn supports_slot_records(&self) -> bool {
        true
    }

    fn slot_record(&self, index: u32) -> Slot {
        self.arena.slot_record(index)
    }

    fn chunk_extent(&self, extent: u32) -> Vec<u8> {
        self.arena.chunk_extent(extent)
    }
}

impl successor::Source for CollectionProbeBacking {
    fn by_key(
        &self,
        _: successor::Base,
        _: crate::trial_map::TrialMapKey,
    ) -> Result<Option<successor::Row>, successor::SourceFault> {
        panic!("collection does not make point lookups");
    }

    fn at_or_after(
        &self,
        _: successor::Base,
        q: u64,
    ) -> Result<Option<successor::Row>, successor::SourceFault> {
        self.seeks
            .borrow_mut()
            .push((q, OBSERVED_COLLECTION_ROUNDS.get()));
        let at = self.rows.partition_point(|row| row.order.ordinal < q);
        Ok(self.rows.get(at).copied())
    }

    fn predecessor(
        &self,
        _: successor::Base,
        _: u64,
    ) -> Result<Option<successor::Order>, successor::SourceFault> {
        panic!("collection does not seek predecessors");
    }

    fn successor(
        &self,
        _: successor::Base,
        _: u64,
    ) -> Result<Option<successor::Order>, successor::SourceFault> {
        panic!("collection does not probe ordering without returning a row");
    }
}

struct CollectionHistory {
    vm: Interp,
    authority: BackingCommitAuthority,
    backing: Rc<CollectionProbeBacking>,
    owner: SlotIndex,
    protected: [SlotIndex; 3],
}

impl CollectionHistory {
    // Five serial WeakMap edges start from one strong key. The indexed
    // owner can either be rooted, the sixth value, or unreachable.
    fn new(reachability: &str, count: u32, forged_extra: bool, trailing_hole: bool) -> Self {
        let mut vm = Interp::new();
        let source = format!(
            r#"
            'use strict';
            globalThis.weakChain = new WeakMap();
            globalThis.firstWeakKey = {{}};
            (() => {{
                const indexed = new Map([[{{}}, {{}}]]);
                let key = firstWeakKey;
                for (let i = 0; i < 5; i++) {{
                    const next = {{}};
                    weakChain.set(key, next);
                    key = next;
                }}
                {reachability}
            }})();
            0;
            "#,
        );
        let (code, names) = ironhorse_compile::compile_atoms(&source).unwrap();
        let code = vm
            .relink_native_delivery(&code, &crate::parse_symbols(&names))
            .unwrap();
        let run = vm
            .run_native_delivery(code.into(), DELIVERY_LIMITS)
            .unwrap();
        assert_eq!(run.completion, DeliveryCompletion::Return);
        let (owner, _, _, entries) = vm
            .collections_snapshot()
            .into_iter()
            .find(|(_, kind, _, entries)| *kind == 0 && !entries.is_empty())
            .unwrap();
        let owner = SlotIndex(owner);
        let [entry]: [(Slot, Slot); 1] = entries.try_into().unwrap();
        let (Payload::Reference(key), Payload::Reference(value)) = (entry.0.value, entry.1.value)
        else {
            panic!("expected reference key and value");
        };
        vm.collections
            .get_mut(&owner)
            .unwrap()
            .clear_entries(&mut vm.side_refs, &mut vm.chunks);

        let scope = successor::Scope {
            namespace: 1,
            generation: 0,
        };
        let header = successor::Header {
            owner: owner.0,
            scope,
            count,
            next_ordinal: u64::from(count) + u64::from(trailing_hole),
        };
        let rows = (0..count + u32::from(forged_extra))
            .map(|ordinal| {
                let key = if ordinal == 0 {
                    Slot::of(entry.0.kind, entry.0.value)
                } else {
                    Slot::number(f64::from(ordinal))
                };
                successor::Row {
                    order: successor::Order {
                        scope,
                        ordinal: u64::from(ordinal),
                    },
                    canonical_key: successor::reference_key(key).unwrap(),
                    key,
                    value: Slot::of(entry.1.kind, entry.1.value),
                }
            })
            .collect();
        let backing = Rc::new(CollectionProbeBacking {
            arena: Backing {
                slots: (0..vm.slots.capacity())
                    .map(|i| vm.slots.get(SlotIndex(i)))
                    .collect(),
                chunks: vm.chunks.raw_vec(),
            },
            rows,
            seeks: Default::default(),
        });
        let (slots, chunks, authority) = BackingCommitAuthority::lazy_arenas(
            vm.slots.capacity(),
            vm.slots.free_list().to_vec(),
            vm.slots.live_count(),
            vm.chunks.byte_size(),
            backing.clone(),
        )
        .unwrap();
        vm.slots = slots;
        vm.chunks = chunks;
        vm.mutable_maps = Some(
            successor::Group::new_collection_reference(
                backing.clone(),
                7,
                &[header],
                successor::Inventory {
                    rows: u64::from(count),
                    bytes: u64::from(count) * 65,
                },
            )
            .unwrap(),
        );
        Self {
            vm,
            authority,
            backing,
            owner,
            protected: [owner, key, value],
        }
    }

    fn collect(
        &mut self,
        geometry: NativeCollectionGeometry,
        fuel: u64,
    ) -> Result<NativeCollectionOutcome, NativeCollectionError> {
        self.collect_with_limits(geometry, geometry.limits(fuel))
    }

    fn collect_with_limits(
        &mut self,
        geometry: NativeCollectionGeometry,
        limits: NativeCollectionLimits,
    ) -> Result<NativeCollectionOutcome, NativeCollectionError> {
        OBSERVED_COLLECTION_ROUNDS.set(0);
        match geometry {
            NativeCollectionGeometry::Trial => {
                self.vm.collect_native_indexed(&self.authority, 7, limits)
            }
            NativeCollectionGeometry::Large => {
                self.vm
                    .collect_native_indexed_with_geometry(&self.authority, 7, limits, geometry)
            }
        }
    }
}

#[test]
fn collection_indexed_owner_expands_once_even_after_ephemerons() {
    for (setup, present, row_round, rounds, whole) in [
        (
            "globalThis.direct = indexed; weakChain.set(key, indexed);",
            true,
            0,
            6,
            1_126,
        ),
        ("weakChain.set(key, indexed);", true, 6, 7, 1_125),
        ("", false, 0, 6, 1_121),
    ] {
        for geometry in [
            NativeCollectionGeometry::Trial,
            NativeCollectionGeometry::Large,
        ] {
            let mut history = CollectionHistory::new(setup, 1, false, true);
            let meter = history.vm.meter.raw();
            let free = history.vm.slots.free_list().to_vec();
            assert_eq!(
                history.collect(geometry, whole - 1),
                Err(NativeCollectionError::Budget {
                    receipt: DeliveryReceipt {
                        raw: (whole - 1) << 16,
                        whole: whole - 1,
                        remaining: 0
                    },
                    attempted_raw: u128::from(whole) << 16,
                })
            );
            assert_eq!(history.vm.meter.raw(), meter);
            assert_eq!(history.vm.slots.free_list(), free);
            assert!(history.backing.seeks.borrow().len() <= usize::from(present) * 2);
            history.backing.seeks.borrow_mut().clear();

            let exact = history.collect(geometry, whole).unwrap();
            assert_eq!(
                exact.receipt,
                DeliveryReceipt {
                    raw: whole << 16,
                    whole,
                    remaining: 0
                }
            );
            assert_eq!(exact.gross_raw, u128::from(whole) << 16);
            assert_eq!(OBSERVED_COLLECTION_ROUNDS.get(), rounds);
            assert_eq!(exact.retired.is_none(), present);
            for slot in history.protected {
                assert_eq!(history.vm.slots.is_free_index(slot), !present);
            }
            let seeks = history.backing.seeks.borrow();
            if present {
                assert_eq!(&*seeks, &[(0, row_round), (1, row_round)]);
            } else {
                assert!(seeks.is_empty());
            }
            println!(
                "{geometry:?} receipt={:?} rounds={rounds} seeks={seeks:?}",
                exact.receipt
            );
        }
    }
}

#[test]
fn collection_indexed_header_and_first_extra_row_limits() {
    for geometry in [
        NativeCollectionGeometry::Trial,
        NativeCollectionGeometry::Large,
    ] {
        let mut dense = CollectionHistory::new("globalThis.direct = indexed;", 1, false, false);
        let limits = NativeCollectionLimits {
            max_rows: 0,
            ..geometry.limits(COLLECTION_LIMITS.fuel)
        };
        let meter = dense.vm.meter.raw();
        assert_eq!(
            dense.collect_with_limits(geometry, limits),
            Err(NativeCollectionError::Geometry)
        );
        assert_eq!(dense.vm.meter.raw(), meter);
        assert_eq!(OBSERVED_COLLECTION_ROUNDS.get(), 0);
        assert!(dense.backing.seeks.borrow().is_empty());
        dense.collect(geometry, COLLECTION_LIMITS.fuel).unwrap();
        assert_eq!(&*dense.backing.seeks.borrow(), &[(0, 0)]);

        let mut extra = CollectionHistory::new("globalThis.direct = indexed;", 1, true, true);
        let raw = extra.vm.meter.raw();
        let free = extra.vm.slots.free_list().to_vec();
        assert_eq!(
            extra.collect(geometry, COLLECTION_LIMITS.fuel),
            Err(NativeCollectionError::InvalidGraph)
        );
        assert_eq!(&*extra.backing.seeks.borrow(), &[(0, 0), (1, 0)]);
        assert_eq!(extra.vm.meter.raw(), raw);
        assert_eq!(extra.vm.slots.free_list(), free);
        assert!(!extra.vm.slots.is_free_index(extra.owner));
    }

    let mut history = CollectionHistory::new("globalThis.direct = indexed;", 4_097, false, true);
    assert_eq!(
        history.collect(NativeCollectionGeometry::Trial, COLLECTION_LIMITS.fuel),
        Err(NativeCollectionError::Geometry)
    );
    assert!(history.backing.seeks.borrow().is_empty());
    assert_eq!(OBSERVED_COLLECTION_ROUNDS.get(), 0);
    let large = history
        .collect(NativeCollectionGeometry::Large, COLLECTION_LIMITS.fuel)
        .unwrap();
    assert_eq!(history.backing.seeks.borrow().len(), 4_098);
    assert_eq!(
        large.receipt.whole,
        1 + 4_097 + u64::from(large.stats.slots_live)
    );
}
