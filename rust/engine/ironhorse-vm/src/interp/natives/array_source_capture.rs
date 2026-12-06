//! D1 sparse Array source capture, after TypedArray backing admission.
use crate::interp::{
    Halt, Interp, Slot, Step, admission::ScratchElement, delivery::DeliveryRuntime,
};
use crate::value::SlotIndex;

type Entry = (u32, Slot);
const BLOCK: usize = 1_024;
const ENTRY_BYTES: usize = <Entry as ScratchElement>::CHARGE;

#[derive(Default)]
struct Capture {
    entries: Vec<Entry>,
    requested: usize,
}

impl Capture {
    fn retain(
        &mut self,
        delivery: &mut DeliveryRuntime,
        ceiling: usize,
        index: u32,
        project: impl FnOnce() -> Slot,
    ) -> Result<(), Step> {
        let (mut lo, mut hi) = (0, self.entries.len());
        while lo < hi {
            Interp::charge_delivery_builtin_work(delivery, 1)?;
            let mid = lo + (hi - lo) / 2;
            match index.cmp(&self.entries[mid].0) {
                std::cmp::Ordering::Less => hi = mid,
                std::cmp::Ordering::Equal => return Ok(()),
                std::cmp::Ordering::Greater => lo = mid + 1,
            }
        }

        let len = self.entries.len();
        if len == self.requested {
            Interp::charge_delivery_builtin_work(delivery, len as u64)?;
            let capacity = self
                .requested
                .checked_mul(2)
                .ok_or(Step::Host(Halt::HeapExhausted))?
                .max(1);
            let mut replacement = Interp::reserve_delivery_sort_scratch(
                delivery,
                ceiling,
                capacity,
                ENTRY_BYTES,
                |_, _, _| {},
            )?;
            for block in self.entries.chunks(BLOCK) {
                Interp::charge_delivery_builtin_work(delivery, 0)?;
                replacement.extend_from_slice(block);
            }
            self.entries = replacement;
            // Old capacity was admitted on the previous growth; drop it
            // before releasing its accounting.
            delivery.sort_scratch -= self.requested * ENTRY_BYTES;
            self.requested = capacity;
        }

        if lo < len {
            Interp::charge_delivery_builtin_work(delivery, (len - lo) as u64)?;
            let mut end = len;
            while lo < end {
                Interp::charge_delivery_builtin_work(delivery, 0)?;
                let start = end - (end - lo).min(BLOCK);
                if end == len {
                    self.entries.push(self.entries[len - 1]);
                    end -= 1;
                }
                self.entries.copy_within(start..end, start + 1);
                end = start;
            }
        }

        Interp::charge_delivery_builtin_work(delivery, 1)?;
        let entry = (index, project());
        if lo == len {
            self.entries.push(entry);
        } else {
            self.entries[lo] = entry;
        }
        Ok(())
    }
}

impl Interp {
    /// The caller retains the delivery scratch mark through all conversions.
    /// It must drop the returned vector (or unwind the partially built
    /// capture) before restoring that mark.
    pub(in crate::interp) fn capture_array_source(
        &mut self,
        source: SlotIndex,
    ) -> Result<Vec<Entry>, Step> {
        let array = &self.arrays[&source];
        let length = array.length;
        if length == 0 {
            return Ok(Vec::new());
        }

        let mut capture = Capture::default();
        let ceiling = self.chunks.ceiling();
        let delivery = self.meter.delivery.as_mut().unwrap();
        Self::charge_delivery_builtin_work(delivery, 1)?;
        for (&index, &item) in array.items() {
            Self::charge_delivery_builtin_work(delivery, 1)?;
            capture.retain(delivery, ceiling, index, || item)?;
        }

        let mut owner = source;
        while !owner.is_null() && (capture.entries.len() as u32) < length {
            if owner != source {
                self.charge_builtin_work(1)?;
            }
            let mut next = self.slots.get(owner).next;
            while let Some(slot) = self.array_source_next_named_slot(&mut next, true)? {
                if let Some(index) = self.array_source_named_index(slot).filter(|&i| i < length) {
                    let delivery = self.meter.delivery.as_mut().unwrap();
                    capture.retain(delivery, ceiling, index, || Slot::of(slot.kind, slot.value))?;
                }
            }
            if owner != source {
                let delivery = self.meter.delivery.as_mut().unwrap();
                let slots = &self.slots;
                let mapped_arguments = self.arguments_objects.contains(&owner);
                for data in [self.arrays.get(&owner), self.index_props.get(&owner)]
                    .into_iter()
                    .flatten()
                {
                    for (&index, &item) in data.items().range(..length) {
                        Self::charge_delivery_builtin_work(delivery, 1)?;
                        capture.retain(delivery, ceiling, index, || {
                            Self::project_compact_item(slots, mapped_arguments, item)
                        })?;
                    }
                }
            }
            owner = self.instance_prototype(owner);
        }
        Ok(capture.entries)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bulk::ArrayData;
    use crate::interp::delivery::{DeliveryControl, DeliveryLimits, DeliverySchedule};
    use crate::value::Payload;

    fn runtime(fuel: u64) -> DeliveryRuntime {
        DeliveryRuntime::new(
            DeliveryLimits {
                fuel,
                max_output_bytes: 0,
                max_output_records: 0,
            },
            DeliveryControl::default(),
            0,
            DeliverySchedule::CombinedDiscovery,
        )
    }

    fn bind_named(vm: &mut Interp, owner: SlotIndex, props: &[(&'static str, i32)]) {
        let mut tail = owner;
        for &(name, value) in props {
            let mut slot = Slot::integer(value);
            slot.id = vm.intern_static_key(name);
            let property = vm.slots.alloc(slot);
            vm.slots.get_mut(tail).next = property;
            tail = property;
        }
    }

    #[test]
    fn capture_work_keeps_first_values_and_charges_sorted_insertions() {
        // Frozen capture_control ledger in native-combined-discovery-trial.json.
        let mut vm = Interp::new();
        let proto = vm.slots.alloc(Slot::instance(SlotIndex::NULL));
        let source = vm.slots.alloc(Slot::instance(proto));
        for owner in [source, proto] {
            let mut array = ArrayData::default();
            array.length = 4;
            vm.arrays.insert(owner, array);
        }
        vm.array_item_set(source, 2, Slot::integer(20), false);
        vm.array_item_set(proto, 1, Slot::integer(10), false);
        vm.index_prop_set(proto, 3, Slot::integer(30));
        bind_named(&mut vm, source, &[("2", 200), ("0", 0)]);
        bind_named(&mut vm, proto, &[("0", 100)]);

        vm.meter.delivery = Some(Box::new(runtime(6)));
        let entries = vm.capture_array_source(source).ok().unwrap();
        let values: Vec<_> = entries
            .iter()
            .map(|&(index, slot)| match slot.value {
                Payload::Integer(value) => (index, value),
                _ => panic!("unexpected captured slot"),
            })
            .collect();
        assert_eq!(values, [(0, 0), (1, 10), (2, 20), (3, 30)]);
        let runtime = vm.meter.delivery.as_ref().unwrap();
        assert_eq!(runtime.receipt().raw, 409_600);
        assert_eq!(runtime.sort_scratch, 128);
        drop(entries);
        assert!(vm.restore_sort_scratch(0));
        assert_eq!(vm.meter.delivery.as_ref().unwrap().sort_scratch, 0);
    }

    #[test]
    fn capture_growth_admits_old_and_new_capacity_together() {
        let mut delivery = runtime(10);
        let mut capture = Capture::default();

        // The outer call's scratch stays held until the inner call returns.
        delivery.sort_scratch = 32;
        assert!(
            capture
                .retain(&mut delivery, 96, 2, Slot::undefined)
                .is_ok()
        );
        assert_eq!(delivery.sort_scratch, 64);
        assert!(matches!(
            capture.retain(&mut delivery, 96, 0, Slot::undefined),
            Err(Step::Host(Halt::HeapExhausted))
        ));
        assert_eq!(delivery.sort_scratch, 64);
        assert_eq!(capture.entries.len(), 1);
        assert_eq!(delivery.receipt().raw, 49_152);

        assert!(
            capture
                .retain(&mut delivery, 128, 0, Slot::undefined)
                .is_ok()
        );
        assert_eq!(delivery.sort_scratch, 96);
        assert_eq!(capture.entries.len(), 2);
    }
}
