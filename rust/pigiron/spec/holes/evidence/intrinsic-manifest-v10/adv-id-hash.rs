#![forbid(unsafe_code)]

use std::hash::{Hash, Hasher};

use pigiron_intrinsic_manifest_v10::{intrinsic, objects};

#[derive(Default, Eq, PartialEq)]
struct HashFeed(Vec<u8>);

impl Hasher for HashFeed {
    fn finish(&self) -> u64 {
        unreachable!("test compares hash feeds directly")
    }

    fn write(&mut self, bytes: &[u8]) {
        self.0.extend_from_slice(bytes);
    }
}

// check: INTRINSIC-V10-ID-1
#[test]
fn same_identity_hashes_the_same_from_lookup_and_enumeration() -> Result<(), &'static str> {
    for id in objects() {
        let lookup = intrinsic(id.name()).ok_or("enumerated identity failed lookup")?;
        let (mut a, mut b) = (HashFeed::default(), HashFeed::default());
        id.hash(&mut a);
        lookup.hash(&mut b);
        if id != &lookup || a != b {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}
