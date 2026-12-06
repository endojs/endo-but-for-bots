//! Populate a private ordinary Map with verified Scripts before indexed bootstrap.

use std::rc::Rc;

use ironhorse_vm::{
    aot::{AuthorizedCombinedScript, NativeChildCatalog},
    sha256::Sha256,
    DeliveryCompletion, DeliveryControl, DeliveryLimits, Interp, Payload,
};

const INITIAL_ENTRIES: usize = 2;
const BATCH_ENTRIES: usize = 64;
const TAIL_ENTRIES: usize = BATCH_ENTRIES - INITIAL_ENTRIES;
// Reserve room for the largest ordinary Map rehash in one fill delivery.
const FILL_FUEL: u64 = 4096;
const FILL_DISPATCHES: u64 = 2048;

pub(super) struct ScaleSeed<'a, 'v, 'w> {
    size: usize,
    tail: &'a AuthorizedCombinedScript<'v, 'w>,
    batch: &'a AuthorizedCombinedScript<'v, 'w>,
}

impl<'a, 'v, 'w> ScaleSeed<'a, 'v, 'w> {
    pub(super) fn new(
        size: usize,
        tail: &'a AuthorizedCombinedScript<'v, 'w>,
        batch: &'a AuthorizedCombinedScript<'v, 'w>,
    ) -> Self {
        assert!(
            size == INITIAL_ENTRIES || size >= BATCH_ENTRIES && size.is_multiple_of(BATCH_ENTRIES)
        );
        Self { size, tail, batch }
    }

    pub(super) fn bind(&self, profile: &mut Sha256) {
        profile.update(b"ironhorse:closure-map-scale:v1\0");
        profile.update(&(self.size as u64).to_be_bytes());
        profile.update(&(TAIL_ENTRIES as u64).to_be_bytes());
        profile.update(&(BATCH_ENTRIES as u64).to_be_bytes());
        profile.update(&FILL_FUEL.to_be_bytes());
        profile.update(&FILL_DISPATCHES.to_be_bytes());
        profile.update(self.tail.verified().artifact_id());
        profile.update(self.batch.verified().artifact_id());
    }

    pub(super) fn deliveries(&self) -> impl Iterator<Item = &'a AuthorizedCombinedScript<'v, 'w>> {
        let batches = self.size.saturating_sub(BATCH_ENTRIES) / BATCH_ENTRIES;
        (self.size != INITIAL_ENTRIES)
            .then_some(self.tail)
            .into_iter()
            .chain(std::iter::repeat_n(self.batch, batches))
    }

    pub(super) fn run(&self, machine: &mut Interp, catalog: Rc<NativeChildCatalog>) {
        assert_eq!(map_size(machine), INITIAL_ENTRIES);
        if self.size == INITIAL_ENTRIES {
            return;
        }

        // Both Scripts start at kept.size and append entries at new integer keys.
        let fills = self.deliveries();
        let mut raw = 0;
        let mut dispatched = 0;
        for fill in fills {
            let outcome = fill
                .run_child_delivery_controlled(
                    machine,
                    DeliveryLimits {
                        fuel: FILL_FUEL,
                        max_output_records: 0,
                        max_output_bytes: 0,
                    },
                    DeliveryControl {
                        max_dispatches: Some(FILL_DISPATCHES),
                        ..DeliveryControl::default()
                    },
                    catalog.clone(),
                )
                .expect("run authorized closure Map fill");
            assert_eq!(outcome.completion, DeliveryCompletion::Return);
            assert!(outcome.outputs.is_empty());
            raw += outcome.receipt.raw;
            dispatched += outcome.dispatched;
        }
        assert!(machine.is_publication_quiescent());
        assert_eq!(map_size(machine), self.size);
        println!(
            "indexed closure fill entries={} batches={} dispatched={dispatched} raw={raw}",
            self.size,
            self.size / BATCH_ENTRIES,
        );
    }
}

fn map_size(machine: &Interp) -> usize {
    let root = machine.native_child_snapshot_root().expect("native root");
    let kept = machine
        .snapshot_own_data_property(root, "kept")
        .expect("closure seed Map");
    let Payload::Reference(owner) = kept.value else {
        panic!("expected closure seed Map reference");
    };
    machine
        .collections_rows()
        .into_iter()
        .find(|row| row.owner == owner.0 && row.kind == 0)
        .expect("ordinary closure seed Map")
        .entry_count()
}
