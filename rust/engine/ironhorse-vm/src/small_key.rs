//! Hash maps keyed by the engine's own small integers (symbol ids, slot
//! indexes), hashed by a multiply instead of the standard library's SipHash.
//!
//! SipHash with a random key costs about 20 ns per probe, more than the slot
//! reads the property index and the global binding maps guard. The keys here
//! are assigned by the engine in sequence, never chosen by the guest, so
//! flooding resistance buys nothing. Multiplying by an odd constant is a
//! bijection modulo every power of two, so dense ids keep distinct low bits
//! and short probe sequences. String-keyed maps keep SipHash.
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, Hasher};

#[derive(Default, Clone, Copy)]
pub(crate) struct SmallKeyHasher(u64);

const MULTIPLIER: u64 = 0x9E37_79B9_7F4A_7C15;

impl Hasher for SmallKeyHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }
    // Derived `Hash` impls may write bytes (a discriminant, a slice).
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 = (self.0.rotate_left(8) ^ u64::from(*byte)).wrapping_mul(MULTIPLIER);
        }
    }
    #[inline]
    fn write_u8(&mut self, i: u8) {
        self.write_u64(u64::from(i));
    }
    #[inline]
    fn write_u16(&mut self, i: u16) {
        self.write_u64(u64::from(i));
    }
    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.write_u64(u64::from(i));
    }
    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.0 = (self.0.rotate_left(32) ^ i).wrapping_mul(MULTIPLIER);
    }
    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.write_u64(i as u64);
    }
}

/// The maps' hasher state. It is defined here rather than taken from
/// `std::hash::BuildHasherDefault` so the GC visitation registry's type-graph
/// parser (`tests/gc_visitation_registry.rs`) resolves every type reachable
/// from `Interp` within the crate.
#[derive(Default, Clone, Copy)]
pub(crate) struct SmallKeyState;

impl BuildHasher for SmallKeyState {
    type Hasher = SmallKeyHasher;
    #[inline]
    fn build_hasher(&self) -> SmallKeyHasher {
        SmallKeyHasher(0)
    }
}

pub(crate) type SmallKeyMap<K, V> = HashMap<K, V, SmallKeyState>;
pub(crate) type SmallKeySet<K> = HashSet<K, SmallKeyState>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::SlotIndex;

    fn order<K: std::hash::Hash + Eq + Copy>(keys: &[K]) -> Vec<K> {
        let mut map = SmallKeyMap::default();
        for (value, key) in keys.iter().enumerate() {
            map.insert(*key, value);
        }
        map.keys().copied().collect()
    }

    #[test]
    fn maps_filled_alike_iterate_alike() {
        // With `RandomState` each map draws its own key, and 4,096 keys
        // iterating in the same order twice is vanishingly unlikely.
        let ids: Vec<u16> = (0..4096u16).map(|i| i.wrapping_mul(7919)).collect();
        assert_eq!(order(&ids), order(&ids));
        let slots: Vec<SlotIndex> = (0..4096u32).map(|i| SlotIndex(i * 3 + 1)).collect();
        assert_eq!(order(&slots), order(&slots));
    }

    #[test]
    fn dense_keys_keep_distinct_low_bits() {
        let mut seen = vec![false; 1 << 16];
        for key in 0..=u16::MAX {
            let mut hasher = SmallKeyState.build_hasher();
            hasher.write_u16(key);
            let low = (hasher.finish() & 0xFFFF) as usize;
            assert!(!seen[low], "key {key} collides in the low 16 bits");
            seen[low] = true;
        }
    }
}
