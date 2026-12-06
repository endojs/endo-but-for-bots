//! Delivery work schedule for default numeric TypedArray sorting.
use super::*;

const BLOCK: usize = 1_024;
const RECORD_BYTES: usize = 8;

#[cfg(all(test, feature = "deterministic-math"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SortT1Event {
    Check {
        site: &'static str,
        raw: u128,
        passed: bool,
    },
    Reserve {
        bytes: usize,
        outstanding: usize,
        admitted: bool,
    },
    Work {
        site: &'static str,
        count: usize,
    },
    Release {
        outstanding: usize,
    },
}

#[cfg(all(test, feature = "deterministic-math"))]
type SortT1Observer = Box<dyn FnMut(SortT1Event)>;

#[cfg(all(test, feature = "deterministic-math"))]
thread_local! {
    static SORT_T1_OBSERVER: std::cell::RefCell<Option<SortT1Observer>> =
        const { std::cell::RefCell::new(None) };
}

macro_rules! observe_sort_t1 {
    ($event:expr) => {
        #[cfg(all(test, feature = "deterministic-math"))]
        SORT_T1_OBSERVER.with(|observer| {
            if let Some(observer) = observer.borrow_mut().as_mut() {
                observer($event);
            }
        });
    };
}

#[cfg(all(test, feature = "deterministic-math"))]
#[path = "../../../tests/fixtures/typed_sort_t1.rs"]
mod typed_sort_t1_tests;

/// Keep the original little-endian representation, with the same positive
/// quiet NaN that the ordinary numeric setter writes at each float width.
/// This also lets total comparisons treat all NaNs as equivalent and last.
fn sort_record(kind: u8, bytes: &[u8]) -> u64 {
    let mut record = [0; RECORD_BYTES];
    record[..bytes.len()].copy_from_slice(bytes);
    let bits = u64::from_le_bytes(record);
    match kind {
        2 if f32::from_bits(bits as u32).is_nan() => 0x7fc0_0000,
        3 if f64::from_bits(bits).is_nan() => 0x7ff8_0000_0000_0000,
        11 if bits & 0x7fff > 0x7c00 => 0x7e00,
        _ => bits,
    }
}

fn record_less(kind: u8, left: u64, right: u64) -> bool {
    match kind {
        0 => (left as i64) < (right as i64),
        1 | 7..=10 => left < right,
        2 => f32::from_bits(left as u32)
            .total_cmp(&f32::from_bits(right as u32))
            .is_lt(),
        3 => f64::from_bits(left)
            .total_cmp(&f64::from_bits(right))
            .is_lt(),
        4 => (left as i8) < (right as i8),
        5 => (left as i16) < (right as i16),
        6 => (left as i32) < (right as i32),
        11 => f16_bits_to_f64(left as u16)
            .total_cmp(&f16_bits_to_f64(right as u16))
            .is_lt(),
        _ => unreachable!("intrinsic TypedArray kind"),
    }
}

impl Interp {
    pub(super) fn typed_sort_t1_enabled(&self) -> bool {
        self.meter
            .delivery
            .as_ref()
            .is_some_and(|r| r.typed_sort_t1())
    }

    fn sort_t1_check(&mut self, _site: &'static str, count: usize) -> Result<(), Step> {
        let result = self.charge_builtin_work(count as u64);
        observe_sort_t1!(SortT1Event::Check {
            site: _site,
            raw: self.meter.delivery.as_ref().unwrap().raw,
            passed: result.is_ok(),
        });
        result?;
        Ok(())
    }

    pub(super) fn typed_sort_t1(
        &mut self,
        source: TypedArrayData,
        target: TypedArrayData,
        length: u32,
    ) -> Result<(), Step> {
        let length = length as usize;
        self.sort_t1_check("collect", length)?;
        let outstanding = self.meter.delivery.as_ref().unwrap().sort_scratch;
        let mut records =
            self.reserve_sort_scratch(length, RECORD_BYTES, |_bytes, _outstanding, _admitted| {
                observe_sort_t1!(SortT1Event::Reserve {
                    bytes: _bytes,
                    outstanding: _outstanding,
                    admitted: _admitted,
                });
            })?;
        let result = self.sort_t1_records(source, target, length, &mut records);
        drop(records);
        if self.restore_sort_scratch(outstanding) {
            observe_sort_t1!(SortT1Event::Release { outstanding });
        }
        result
    }

    fn sort_t1_records(
        &mut self,
        source: TypedArrayData,
        target: TypedArrayData,
        length: usize,
        records: &mut Vec<u64>,
    ) -> Result<(), Step> {
        // Both views have their validated length and there are no guest calls.
        // This also bounds offset + length * size by the buffer's byte length.
        let kind = source.kind;
        debug_assert_eq!(kind, target.kind);
        let size = TYPED_ARRAY_TYPES[kind as usize].size as usize;
        let source_offset = source.offset as usize;
        let source_data = self.array_buffers[&source.buffer].data;
        for start in (0..length).step_by(BLOCK) {
            if start != 0 {
                self.sort_t1_check("collect", 0)?;
            }
            let end = (start + BLOCK).min(length);
            let bytes = self
                .chunks
                .payload_range(
                    source_data,
                    source_offset + start * size..source_offset + end * size,
                )
                .expect("validated TypedArray source range");
            records.extend(
                bytes
                    .chunks_exact(size)
                    .map(|bytes| sort_record(kind, bytes)),
            );
            observe_sort_t1!(SortT1Event::Work {
                site: "collect",
                count: end - start
            });
        }

        for index in 1..length {
            let element = records[index];
            let mut destination = index;
            while destination > 0 {
                self.sort_t1_check("compare", 1)?;
                let predecessor = records[destination - 1];
                let smaller = record_less(kind, element, predecessor);
                observe_sort_t1!(SortT1Event::Work {
                    site: "compare",
                    count: 1
                });
                if !smaller {
                    break;
                }
                self.sort_t1_check("shift", 1)?;
                records[destination] = predecessor;
                observe_sort_t1!(SortT1Event::Work {
                    site: "shift",
                    count: 1
                });
                destination -= 1;
            }
            self.sort_t1_check("place", 1)?;
            records[destination] = element;
            observe_sort_t1!(SortT1Event::Work {
                site: "place",
                count: 1
            });
        }

        self.sort_t1_check("writeback", length)?;
        let target_offset = target.offset as usize;
        let target_data = self.array_buffers[&target.buffer].data;
        for (block, elements) in records.chunks(BLOCK).enumerate() {
            if block != 0 {
                self.sort_t1_check("writeback", 0)?;
            }
            let start = target_offset + block * BLOCK * size;
            let end = start + elements.len() * size;
            let bytes = self
                .chunks
                .payload_range_mut(target_data, start..end)
                .expect("validated TypedArray target range");
            for (element, slot) in elements.iter().zip(bytes.chunks_exact_mut(size)) {
                slot.copy_from_slice(&element.to_le_bytes()[..size]);
            }
            observe_sort_t1!(SortT1Event::Work {
                site: "writeback",
                count: elements.len()
            });
        }
        Ok(())
    }
}
