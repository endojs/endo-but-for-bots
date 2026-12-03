#![forbid(unsafe_code)]

use pigiron_regexp_case_data::Unicode16;
use pigiron_regexp_matcher::{Canonicalize16, Mode};

const UNIT_CANONICAL: &str = "6d2cddc66cff1b9f0a5bfc969594fb1882d4963343793e22b6c0222fa8f1d651";
const UNIT_VARIANTS: &str = "9b223d9c81e303aa7042e0d797a3403f8ad37c44b35c5bfec4dcb8ca0165010f";
const UNICODE_CANONICAL: &str = "dfcf2384ab399b28c35596eecdd81a8bb062abe1cab7a435c461962127532337";
const UNICODE_VARIANTS: &str = "ca6b3758e7372c99100fc8a313df0ccbb85bef1de4e3d4284f706d472b1c7436";

fn canonical_digest(mode: Mode, limit: u32) -> String {
    let mut sha = Sha256::new();
    for input in 0..=limit {
        sha.append(&Unicode16.canonicalize(mode, input).to_be_bytes());
    }
    sha.finish()
}

fn variants_digest(mode: Mode, limit: u32, sentinel: u32) -> Option<String> {
    let mut sha = Sha256::new();
    for input in 0..=limit {
        let mut out = [sentinel; 4];
        let count = Unicode16.variants(mode, input, &mut out);
        if !(1..=out.len()).contains(&count) {
            return None;
        }
        sha.append(&[count as u8]);
        for member in &out[..count] {
            sha.append(&member.to_be_bytes());
        }
    }
    Some(sha.finish())
}

// RECASE-DATA-1: These checks witness the compiled mappings against pinned
// fingerprints. Input digests, generator reproducibility, and the license
// reference require separate offline evidence.
// check: RECASE-UNIT-1, RECASE-DATA-1
#[test]
fn unit_canonical_fingerprint() -> Result<(), &'static str> {
    sha256_standard_vectors()?;
    if canonical_digest(Mode::Unit, 0xffff) != UNIT_CANONICAL {
        return Err("specgraph assertion");
    }
    Ok(())
}

// check: RECASE-UNICODE-1, RECASE-DATA-1
#[test]
fn unicode_canonical_fingerprint() -> Result<(), &'static str> {
    if canonical_digest(Mode::Unicode, 0x10ffff) != UNICODE_CANONICAL {
        return Err("specgraph assertion");
    }
    Ok(())
}

// check: RECASE-VARIANTS-1, RECASE-DATA-1
#[test]
fn unit_variants_fingerprint() -> Result<(), &'static str> {
    if variants_digest(Mode::Unit, 0xffff, u32::MAX).as_deref() != Some(UNIT_VARIANTS) {
        return Err("specgraph assertion");
    }
    Ok(())
}

// check: RECASE-VARIANTS-1, RECASE-DATA-1
#[test]
fn unicode_variants_fingerprint() -> Result<(), &'static str> {
    if variants_digest(Mode::Unicode, 0x10ffff, u32::MAX - 1).as_deref() != Some(UNICODE_VARIANTS) {
        return Err("specgraph assertion");
    }
    Ok(())
}

fn has_group(mode: Mode, input: u32, expected: &[u32]) -> bool {
    [0xdead_beef, 0xfeed_face].into_iter().all(|sentinel| {
        let mut out = [sentinel; 4];
        let count = Unicode16.variants(mode, input, &mut out);
        out.get(..count) == Some(expected)
    })
}

// check: RECASE-UNIT-1, RECASE-UNICODE-1, RECASE-VARIANTS-1
#[test]
fn boundaries_and_case_witnesses() -> Result<(), &'static str> {
    let witnesses = [
        (0x006b, 0x004b, 0x006b),
        (0x212a, 0x212a, 0x006b),
        (0x017f, 0x017f, 0x0073),
        (0x0131, 0x0131, 0x0131),
        (0x0130, 0x0130, 0x0130),
        (0x03a3, 0x03a3, 0x03c3),
        (0x03c2, 0x03a3, 0x03c3),
        (0x00df, 0x00df, 0x00df),
        (0x1e9e, 0x1e9e, 0x00df),
        (0x1f80, 0x1f80, 0x1f80),
        (0x1f88, 0x1f88, 0x1f80),
        (0x0264, 0xa7cb, 0x0264),
        (0xa7cb, 0xa7cb, 0x0264),
        (0x10400, 0x10400, 0x10428),
        (0xd800, 0xd800, 0xd800),
        (0xdc00, 0xdc00, 0xdc00),
    ];
    for (input, unit, unicode) in witnesses {
        if Unicode16.canonicalize(Mode::Unit, input) != unit
            || Unicode16.canonicalize(Mode::Unicode, input) != unicode
        {
            return Err("specgraph assertion");
        }
    }
    for (mode, inputs) in [
        (Mode::Unit, [0x10000, u32::MAX]),
        (Mode::Unicode, [0x110000, u32::MAX]),
    ] {
        for input in inputs {
            if Unicode16.canonicalize(mode, input) != input || !has_group(mode, input, &[input]) {
                return Err("specgraph assertion");
            }
        }
        for input in 0xd800..=0xdfff {
            if Unicode16.canonicalize(mode, input) != input || !has_group(mode, input, &[input]) {
                return Err("specgraph assertion");
            }
        }
    }
    if !has_group(Mode::Unit, 0x212a, &[0x212a]) {
        return Err("specgraph assertion");
    }
    for group in [
        &[0x004b, 0x006b, 0x212a][..],
        &[0x0345, 0x0399, 0x03b9, 0x1fbe][..],
        &[0x10400, 0x10428][..],
    ] {
        for &input in group {
            if !has_group(Mode::Unicode, input, group) {
                return Err("specgraph assertion");
            }
        }
    }
    Ok(())
}

// The public result bounds the required prefix under RECASE-COST-1.
// This observes prefix size and lookup determinism only. Internal write and
// probe counts, initialization, allocation, I/O, and host casing require inspection.
// check: RECASE-VARIANTS-1, RECASE-COST-1
#[test]
fn equivalence_partition_and_prefix_bound() -> Result<(), &'static str> {
    for (mode, limit, rows, groups) in [
        (Mode::Unit, 0xffff, 1166, 1141),
        (Mode::Unicode, 0x10ffff, 1484, 1454),
    ] {
        let (mut nonidentity, mut nontrivial, mut largest) = (0, 0, 0);
        for input in 0..=limit {
            let representative = Unicode16.canonicalize(mode, input);
            if representative > limit
                || Unicode16.canonicalize(mode, representative) != representative
            {
                return Err("specgraph assertion");
            }
            let mut out = [u32::MAX; 4];
            let count = Unicode16.variants(mode, input, &mut out);
            let Some(members) = out.get(..count) else {
                return Err("specgraph assertion");
            };
            if !members.contains(&input)
                || !members.contains(&representative)
                || !members.windows(2).all(|pair| pair[0] < pair[1])
                || !members.iter().all(|&member| {
                    member <= limit && Unicode16.canonicalize(mode, member) == representative
                })
                || !has_group(mode, representative, members)
            {
                return Err("specgraph assertion");
            }
            nonidentity += usize::from(input != representative);
            nontrivial += usize::from(input == representative && count > 1);
            largest = largest.max(count);
        }
        if (nonidentity, nontrivial, largest) != (rows, groups, 4) {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}

// Standalone SHA-256 for the four independent registry streams. The fixed
// block buffer handles short appends without materializing an entire stream.
struct Sha256 {
    state: [u32; 8],
    block: [u8; 64],
    used: usize,
    bytes: u64,
}

impl Sha256 {
    fn new() -> Self {
        Self {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ],
            block: [0; 64],
            used: 0,
            bytes: 0,
        }
    }

    fn append(&mut self, mut bytes: &[u8]) {
        self.bytes += bytes.len() as u64;
        while !bytes.is_empty() {
            let count = bytes.len().min(64 - self.used);
            self.block[self.used..self.used + count].copy_from_slice(&bytes[..count]);
            self.used += count;
            bytes = &bytes[count..];
            if self.used == 64 {
                self.compress();
                self.used = 0;
            }
        }
    }

    fn finish(mut self) -> String {
        let bits = self.bytes * 8;
        self.append(&[0x80]);
        let zeros = (56 + 64 - self.used) % 64;
        self.append(&[0; 64][..zeros]);
        self.append(&bits.to_be_bytes());
        self.state
            .iter()
            .map(|word| format!("{word:08x}"))
            .collect()
    }

    fn compress(&mut self) {
        const K: [u32; 64] = [
            0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
            0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
            0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
            0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
            0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
            0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
            0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
            0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
            0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
            0xc67178f2,
        ];
        let mut words = [0_u32; 64];
        for (word, chunk) in words.iter_mut().zip(self.block.chunks_exact(4)) {
            *word = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        }
        for i in 16..64 {
            let x = words[i - 15];
            let y = words[i - 2];
            let s0 = x.rotate_right(7) ^ x.rotate_right(18) ^ (x >> 3);
            let s1 = y.rotate_right(17) ^ y.rotate_right(19) ^ (y >> 10);
            words[i] = words[i - 16]
                .wrapping_add(s0)
                .wrapping_add(words[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for (constant, word) in K.into_iter().zip(words) {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let choice = (e & f) ^ (!e & g);
            let t1 = h
                .wrapping_add(s1)
                .wrapping_add(choice)
                .wrapping_add(constant)
                .wrapping_add(word);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let majority = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(majority);
            [a, b, c, d, e, f, g, h] = [t1.wrapping_add(t2), a, b, c, d.wrapping_add(t1), e, f, g];
        }
        for (state, word) in self.state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *state = state.wrapping_add(word);
        }
    }
}

fn sha256_standard_vectors() -> Result<(), &'static str> {
    let vectors = [
        (
            &b""[..],
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        ),
        (
            &b"abc"[..],
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        ),
        (
            &b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"[..],
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1",
        ),
    ];
    for (message, expected) in vectors {
        for chunk_size in [1, 7, 64] {
            let mut sha = Sha256::new();
            for chunk in message.chunks(chunk_size) {
                sha.append(chunk);
            }
            if sha.finish() != expected {
                return Err("SHA-256 helper failed a standard vector");
            }
        }
    }
    Ok(())
}
