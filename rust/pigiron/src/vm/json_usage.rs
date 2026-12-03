//! Transient quotas shared by JSON calls across guest reentry.

use super::{Stop, StoreGroup, Vm, VmResult};

const ACTIVATIONS: usize = 32;
const FRAMES: usize = 256;
const KEYS: usize = 131_074;
const KEY_UNITS: usize = 2_097_152;
const BYTES: usize = 16_777_216;
const FRAME_BYTES: usize = 128;
const ACTIVATION_BYTES: usize = 128;
const KEY_BYTES: usize = 32;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct JsonUsage {
    activations: usize,
    frames: usize,
    keys: usize,
    key_units: usize,
    bytes: usize,
}

impl JsonUsage {
    pub(super) fn remaining_frames(self) -> usize {
        FRAMES - self.frames
    }

    pub(super) fn remaining_keys(self) -> usize {
        KEYS - self.keys
    }

    pub(super) fn remaining_key_units(self) -> usize {
        KEY_UNITS - self.key_units
    }

    pub(super) fn remaining_bytes(self) -> usize {
        BYTES - self.bytes
    }

    pub(super) fn reserve_bytes(&mut self, bytes: usize) -> VmResult<()> {
        if bytes > self.remaining_bytes() {
            return Err(Stop::Resource("json-live-bytes"));
        }
        self.bytes += bytes;
        Ok(())
    }

    pub(super) fn release_bytes(&mut self, bytes: usize) {
        self.bytes -= bytes;
    }

    fn enter(&mut self) -> VmResult<()> {
        if self.activations == ACTIVATIONS {
            return Err(Stop::Resource("json-activations"));
        }
        self.reserve_bytes(ACTIVATION_BYTES)?;
        self.activations += 1;
        Ok(())
    }

    pub(super) fn reserve_frame(&mut self) -> VmResult<()> {
        if self.frames == FRAMES {
            return Err(Stop::Resource("json-frames"));
        }
        self.reserve_bytes(FRAME_BYTES)?;
        self.frames += 1;
        Ok(())
    }

    pub(super) fn release_frame(&mut self) {
        self.frames -= 1;
        self.release_bytes(FRAME_BYTES);
    }

    pub(super) fn reserve_key(&mut self, count: usize, units: usize) -> VmResult<()> {
        if count > self.remaining_keys() {
            return Err(Stop::Resource("json-key-count"));
        }
        if units > self.remaining_key_units() {
            return Err(Stop::Resource("json-key-code-units"));
        }
        // Both products are bounded by the admitted key and code-unit limits.
        self.reserve_bytes(KEY_BYTES * count + 2 * units)?;
        self.keys += count;
        self.key_units += units;
        Ok(())
    }

    pub(super) fn release_key(&mut self, count: usize, units: usize) {
        self.keys -= count;
        self.key_units -= units;
        self.release_bytes(KEY_BYTES * count + 2 * units);
    }
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn with_json_activation<T>(
        &mut self,
        action: impl FnOnce(&mut Self) -> VmResult<T>,
    ) -> VmResult<T> {
        let enclosing = self.json_usage;
        self.json_usage.enter()?;
        let result = self.charge(1).and_then(|()| action(self));
        self.json_usage = enclosing;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_reservations_do_not_leak_on_partial_failure() {
        let mut budget = JsonUsage::default();
        budget.enter().unwrap();
        budget.reserve_frame().unwrap();
        budget.reserve_key(2, 3).unwrap();
        budget.reserve_bytes(budget.remaining_bytes() - 33).unwrap();
        let before = budget;
        assert!(matches!(
            budget.reserve_key(1, 1),
            Err(Stop::Resource("json-live-bytes"))
        ));
        assert_eq!(budget, before);
        budget.reserve_key(1, 0).unwrap();
        budget.release_key(1, 0);
        assert_eq!(budget, before);
        budget.release_frame();
        assert_eq!(budget.remaining_frames(), FRAMES);
    }
}
