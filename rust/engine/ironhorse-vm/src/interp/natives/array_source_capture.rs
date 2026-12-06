//! D1 sparse Array source capture, after TypedArray backing admission.
use crate::interp::{
    admission::ScratchElement, delivery::DeliveryRuntime, Halt, Interp, Slot, Step,
};
use crate::value::SlotIndex;

type Entry = (u32, Slot);
const BLOCK: usize = 1_024;
const ENTRY_BYTES: usize = <Entry as ScratchElement>::CHARGE;

#[cfg(test)]
mod observation {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(super) enum CaptureEvent {
        Start(usize),
        Block {
            growth: bool,
            count: usize,
            outstanding: usize,
        },
        Released(usize),
    }

    type CaptureObserver = Box<dyn FnMut(CaptureEvent)>;

    thread_local! {
        pub(super) static CAPTURE_OBSERVER: std::cell::RefCell<Option<CaptureObserver>> = const {
            std::cell::RefCell::new(None)
        };
    }

    pub(super) fn observe(event: CaptureEvent) {
        CAPTURE_OBSERVER.with(|observer| {
            if let Some(observe) = observer.borrow_mut().as_mut() {
                observe(event);
            }
        });
    }
}

#[cfg(test)]
pub(super) fn observe_release(outstanding: usize) {
    observation::observe(observation::CaptureEvent::Released(outstanding));
}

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
                #[cfg(test)]
                {
                    observation::observe(observation::CaptureEvent::Block {
                        growth: true,
                        count: block.len(),
                        outstanding: delivery.sort_scratch,
                    });
                }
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
                let count = (end - lo).min(BLOCK);
                let start = end - count;
                if end == len {
                    self.entries.push(self.entries[len - 1]);
                    end -= 1;
                }
                self.entries.copy_within(start..end, start + 1);
                end = start;
                #[cfg(test)]
                {
                    observation::observe(observation::CaptureEvent::Block {
                        growth: false,
                        count,
                        outstanding: delivery.sort_scratch,
                    });
                }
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
        #[cfg(test)]
        {
            observation::observe(observation::CaptureEvent::Start(
                self.meter.delivery.as_ref().unwrap().sort_scratch,
            ));
        }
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

#[cfg(all(test, feature = "deterministic-math"))]
mod tests {
    use super::observation::{CaptureEvent, CAPTURE_OBSERVER};
    use super::*;
    use crate::bulk::ArrayData;
    use crate::interp::delivery::{
        DeliveryCompletion, DeliveryControl, DeliveryError, DeliveryLimits, DeliveryOutcome,
        DeliveryQuota, DeliverySchedule,
    };
    use crate::value::Payload;
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };

    const FUNDED: u64 = 10_000_000;

    fn run(
        vm: &mut Interp,
        source: &str,
        cancellation: Option<Arc<AtomicBool>>,
    ) -> Result<DeliveryOutcome, DeliveryError> {
        let (code, names) = ironhorse_compile::compile_atoms(source).unwrap();
        let code = vm
            .relink_native_delivery(&code, &crate::parse_symbols(&names))
            .unwrap();
        vm.run_combined_delivery_controlled(
            code.into(),
            DeliveryLimits {
                fuel: FUNDED,
                max_output_bytes: 0,
                max_output_records: 0,
            },
            DeliveryControl {
                cancellation,
                ..DeliveryControl::default()
            },
        )
    }

    fn observed(
        vm: &mut Interp,
        source: &str,
        stop_after: Option<CaptureEvent>,
    ) -> (Result<DeliveryOutcome, DeliveryError>, Vec<CaptureEvent>) {
        struct Observer;
        impl Drop for Observer {
            fn drop(&mut self) {
                CAPTURE_OBSERVER.with(|observer| *observer.borrow_mut() = None);
            }
        }

        let events = Rc::new(RefCell::new(Vec::new()));
        let journal = Rc::clone(&events);
        let cancelled = Arc::new(AtomicBool::new(false));
        let signal = Arc::clone(&cancelled);
        CAPTURE_OBSERVER.with(|observer| {
            assert!(observer.borrow().is_none());
            *observer.borrow_mut() = Some(Box::new(move |event| {
                journal.borrow_mut().push(event);
                if stop_after == Some(event) {
                    signal.store(true, Ordering::Relaxed);
                }
            }));
        });
        let scope = Observer;
        let result = run(vm, source, Some(cancelled));
        drop(scope);
        (result, Rc::try_unwrap(events).unwrap().into_inner())
    }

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
        assert!(capture
            .retain(&mut delivery, 96, 2, Slot::undefined)
            .is_ok());
        assert_eq!(delivery.sort_scratch, 64);
        assert!(matches!(
            capture.retain(&mut delivery, 96, 0, Slot::undefined),
            Err(Step::Host(Halt::HeapExhausted))
        ));
        assert_eq!(delivery.sort_scratch, 64);
        assert_eq!(capture.entries.len(), 1);
        assert_eq!(delivery.receipt().raw, 49_152);

        assert!(capture
            .retain(&mut delivery, 128, 0, Slot::undefined)
            .is_ok());
        assert_eq!(delivery.sort_scratch, 96);
        assert_eq!(capture.entries.len(), 2);
    }

    #[test]
    fn capture_cancellation_between_move_blocks_releases_scratch() {
        const COPY: &str = r#"'use strict';
            const source = new Array(4096);
            for (let i = 1; i <= 2048; ++i) source[i] = i;
            Object.setPrototypeOf(source, Object.assign(Object.create(Array.prototype), {0: 7}));
            const result = new Uint8Array(source);
            if (result[0] !== 7 || result[1] !== 1 || result[2048] !== 0) throw 1;
        "#;
        let (funded, funded_events) = observed(&mut Interp::new(), COPY, None);
        let funded = funded.unwrap();
        let plain = run(&mut Interp::new(), COPY, None).unwrap();
        assert_eq!(funded.completion, DeliveryCompletion::Return);
        assert_eq!(funded, plain);
        for target in [
            CaptureEvent::Block {
                growth: true,
                count: 1024,
                outstanding: (2048 + 4096) * 32,
            },
            CaptureEvent::Block {
                growth: false,
                count: 1024,
                outstanding: 4096 * 32,
            },
        ] {
            let first = funded_events
                .iter()
                .position(|event| *event == target)
                .unwrap();
            assert_eq!(funded_events[first + 1], target);
            let (result, events) = observed(&mut Interp::new(), COPY, Some(target));
            assert_eq!(result, Err(DeliveryError::Cancelled));
            assert_eq!(&events[..=first], &funded_events[..=first]);
            assert_eq!(&events[first + 1..], &[CaptureEvent::Released(0)]);
        }
    }

    #[test]
    fn capture_starts_only_after_backing_admission() {
        const OVERLONG: &str = r#"'use strict';
            const source = new Array(268435456);
            source[0] = { valueOf() { throw 1; } };
            try {
                new Float64Array(source);
                throw 2;
            } catch (error) {
                if (!(error instanceof RangeError)) throw error;
            }
        "#;
        let (result, events) = observed(&mut Interp::new(), OVERLONG, None);
        assert_eq!(result.unwrap().completion, DeliveryCompletion::Return);
        assert!(events.is_empty());

        let mut vm = Interp::new();
        vm.set_chunk_ceiling(1024 * 1024).unwrap();
        let (quota, events) = observed(
            &mut vm,
            "'use strict'; new Uint8Array(new Array(1048576));",
            None,
        );
        assert!(matches!(
            quota,
            Err(DeliveryError::Quota {
                resource: DeliveryQuota::Heap,
                ..
            })
        ));
        assert!(events.is_empty());
    }

    #[test]
    fn capture_and_sorts_share_nested_scratch() {
        const CAPTURE_OUTER: &str = r#"'use strict';
            source[0] = { valueOf() { %SORT%; return 7; } };
            if (new Uint8Array(source)[0] !== 7) throw 1;
        "#;
        const SORT_OUTER: &str = r#"'use strict';
            [0, 1].sort((a, b) => {
                if (new Uint8Array(source)[1] !== 1) throw 1;
                return a - b;
            });
        "#;
        let fresh = |extra, ceiling| {
            let mut vm = Interp::new();
            let setup = r#"'use strict';
                globalThis.source = new Array(2048);
                for (let i = 0; i < source.length; ++i) source[i] = i;
            "#;
            run(&mut vm, &format!("{setup} {extra}"), None).unwrap();
            vm.set_chunk_ceiling(ceiling).unwrap();
            vm
        };
        const CAPTURE: usize = 2048 * 32;
        const SORT_BUFFERS: usize = 2 * 2 * 24;
        let s1 = CAPTURE_OUTER.replace("%SORT%", "[long, long].sort();");
        let t1 = CAPTURE_OUTER.replace("%SORT%", "typed.sort();");
        for (script, extra, peak, outer_scratch) in [
            (
                s1.as_str(),
                r#"globalThis.long = "p".repeat(32768);"#,
                CAPTURE + SORT_BUFFERS + 2 * 2 * 32768,
                0,
            ),
            (
                t1.as_str(),
                "globalThis.typed = new Uint8Array(16384);",
                CAPTURE + 8 * 16384,
                0,
            ),
            (
                SORT_OUTER,
                "",
                (1024 + 2048) * 32 + SORT_BUFFERS,
                SORT_BUFFERS,
            ),
        ] {
            let (ok, events) = observed(&mut fresh(extra, peak), script, None);
            assert_eq!(ok.unwrap().completion, DeliveryCompletion::Return);
            assert_eq!(events.first(), Some(&CaptureEvent::Start(outer_scratch)));
            assert_eq!(events.last(), Some(&CaptureEvent::Released(outer_scratch)));
            let (refused, events) = observed(&mut fresh(extra, peak - 1), script, None);
            assert!(
                matches!(&refused, Err(DeliveryError::Quota {
                    resource: DeliveryQuota::Heap,
                    limit,
                    ..
                }) if *limit == (peak - 1) as u64),
                "peak {peak}: {refused:?}"
            );
            assert_eq!(events.first(), Some(&CaptureEvent::Start(outer_scratch)));
            assert_eq!(events.last(), Some(&CaptureEvent::Released(outer_scratch)));
        }
    }
}
