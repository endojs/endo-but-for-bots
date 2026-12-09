//! String storage access, construction, and primitive formatting.
use super::*;

impl Interp {
    /// The content bytes of a heap string (up to the C NUL terminator, or
    /// the whole payload for an interned string stored without one): XS's
    /// `mxStringLength`/`c_strlen` view of a string value.
    #[inline]
    /// The raw stored payload of a string value: its **UTF-16 big-endian**
    /// code-unit bytes (2 bytes per code unit, revised 2026-07-06 from the
    /// CESU-8 build — design § Value and heap model). There is no NUL
    /// terminator (a UTF-16 code unit U+0000 is `00 00`, so a byte scan
    /// cannot mark the end); the length comes from the chunk header. Big-
    /// endian is chosen so byte-lexicographic order over this slice equals
    /// UTF-16 code-unit order, which is exactly the ECMAScript string
    /// ordering — the relational/equality opcodes therefore compare these
    /// bytes directly with no decode.
    pub(super) fn str_content(
        &self,
        off: crate::value::ChunkOffset,
    ) -> crate::value::ChunkSlice<'_> {
        self.chunks.payload(off)
    }

    /// The string value's code units (`str_content` decoded from UTF-16BE).
    pub(super) fn str_units(&self, off: crate::value::ChunkOffset) -> Vec<u16> {
        string_decode_instrumentation::record();
        be16_to_units(&self.str_content(off))
    }

    /// The single code unit at `index`, read straight out of the stored
    /// UTF-16BE payload.
    ///
    /// O(1), and that is the point: reading one unit through [`Self::str_units`]
    /// decodes and ALLOCATES the whole string first, so walking a String
    /// wrapper's units one at a time was quadratic. At 70,000 units
    /// `harden(new String('x'.repeat(70000)))` spent over 400 seconds for
    /// ~18,000 computrons — work the meter cannot see, which is a denial of
    /// service in a metered engine even though nothing is minted.
    pub(super) fn str_unit_at(&self, off: crate::value::ChunkOffset, index: u32) -> Option<u16> {
        let at = (index as usize).checked_mul(2)?;
        let bytes = self.chunks.payload_range(off, at..at.checked_add(2)?)?;
        Some(u16::from_be_bytes([bytes[0], bytes[1]]))
    }

    /// The string value's code-unit length (`length`, O(1) — half the stored
    /// byte payload, no decode walk).
    #[inline]
    pub(super) fn str_len(&self, off: crate::value::ChunkOffset) -> usize {
        self.chunks.len_of(off) / 2
    }

    /// The string value rendered to a Rust `String` (`String::from_utf16_lossy`
    /// over the code units), only for display/debug diagnostics. Guest value
    /// and source production must use code units; grammar parsing must use
    /// `str_scalar_text` and handle invalid input explicitly.
    pub(super) fn str_text_lossy(&self, off: crate::value::ChunkOffset) -> String {
        String::from_utf16_lossy(&self.str_units(off))
    }

    /// Convert only when all units form Unicode scalar values. Grammar
    /// consumers must choose their specified invalid-input result on None.
    pub(super) fn str_scalar_text(&self, off: crate::value::ChunkOffset) -> Option<String> {
        String::from_utf16(&self.str_units(off)).ok()
    }

    /// StringNumericLiteral cannot contain an unpaired surrogate.
    pub(super) fn str_number(&self, off: crate::value::ChunkOffset) -> f64 {
        self.str_scalar_text(off)
            .map_or(f64::NAN, |text| string_to_number(text.as_bytes(), true))
    }

    /// Allocate a String value's chunk from **UTF-8 text** bytes, encoding them
    /// to the stored UTF-16BE form. Unmetered — callers that meter the
    /// allocation do so separately (at code-unit granularity). For text that is
    /// pure ASCII (rendered numbers, names, typeof atoms) the code-unit count
    /// equals the input byte count.
    pub(super) fn alloc_str_text(&mut self, text: &str) -> crate::value::ChunkOffset {
        let units: Vec<u16> = text.encode_utf16().collect();
        self.chunks.alloc(&units_to_be16(&units))
    }

    /// Allocate and price UTF-8 text using the same UTF-16 length as storage.
    pub(super) fn alloc_str_text_metered(
        &mut self,
        text: &[u8],
    ) -> Result<crate::value::ChunkOffset, Step> {
        let text = String::from_utf8_lossy(text);
        let count = text.encode_utf16().count();
        self.charge_and_check(string_chunk_cost(count as u64))?;
        self.admit_scratch::<u16>(count)?;
        let mut units = Self::reserved_vec(count)?;
        units.extend(text.encode_utf16());
        Ok(self.chunks.alloc(&units_to_be16(&units)))
    }

    /// Allocate a fresh String slot from **UTF-8 text** `bytes`, decoding them
    /// to UTF-16 code units and storing them as UTF-16BE. Metered by code-unit
    /// length (`n_units + 1`, the re-based O(n) string-op weight; for ASCII
    /// text this equals the old CESU-8 `len + 1`, so ASCII results meter
    /// identically). An empty result reuses the interned empty string (no
    /// chunk), exactly as XS returns `mxEmptyString`.
    pub(super) fn new_string_metered(&mut self, bytes: &[u8]) -> Slot {
        let units: Vec<u16> = String::from_utf8_lossy(bytes).encode_utf16().collect();
        self.new_string_units(&units)
    }

    /// Allocate a fresh String slot from UTF-16 code `units` (the direct
    /// storage form — used where the result is a code-unit slice of an existing
    /// string, so lone surrogates survive without a lossy text round-trip).
    /// Metered by code-unit length (`n_units + 1`); an empty result is the
    /// interned empty string (no metered chunk).
    pub(super) fn new_string_units(&mut self, units: &[u16]) -> Slot {
        if units.is_empty() {
            // XS's `mxEmptyString` — an interned "", no metered fxNewChunk.
            let off = self.chunks.alloc(&[]);
            return Slot::of(Kind::String, Payload::String(off));
        }
        self.meter.tick_string(units.len() as u64);
        let off = self.chunks.alloc(&units_to_be16(units));
        Slot::of(Kind::String, Payload::String(off))
    }

    /// String `+`: `ToString` both operands and concatenate, metering
    /// exactly at XS's sites — a `ToString` of a number allocates its
    /// rendered chunk (`tick_chunk_new(len+1)`; `ToString` of a
    /// string/boolean/null/undefined is an interned or identity no-op with
    /// no allocation), and `fxConcatString` allocates the joined chunk
    /// `fxNewChunk(aSize + bSize + 1)`. The result is a new heap String.
    pub(super) fn concat_add(&mut self, a: Slot, b: Slot) {
        if let (Payload::String(a), Payload::String(b)) = (a.value, b.value) {
            // Both payloads are UTF-16BE, so the joined string is their byte
            // concatenation: copy arena to arena without decoding. Metered by
            // the same code-unit count as the decoding path below.
            let units = (self.chunks.len_of(a) + self.chunks.len_of(b)) / 2;
            self.meter.tick_string(units as u64);
            let off = self.chunks.alloc_concat(a, b);
            self.push(Slot::of(Kind::String, Payload::String(off)));
            return;
        }
        let ua = self.to_string_units_metered(a);
        let ub = self.to_string_units_metered(b);
        // fxConcatString: one fxNewChunk over the joined code units. Metered by
        // total code-unit length (`+1`, the re-based O(n) string weight; for
        // ASCII operands this equals the old CESU-8 `aSize + bSize + 1`).
        self.meter.tick_string((ua.len() + ub.len()) as u64);
        let mut joined = Vec::with_capacity(ua.len() + ub.len());
        joined.extend_from_slice(&ua);
        joined.extend_from_slice(&ub);
        let off = self.chunks.alloc(&units_to_be16(&joined));
        self.push(Slot::of(Kind::String, Payload::String(off)));
    }

    /// `ToString` of a primitive to its content bytes (no NUL), metering
    /// the allocation XS's `fxToString` performs: a number renders to a
    /// fresh chunk (`fxNumberToString` → `tick_chunk_new(len+1)`); a string
    /// is identity and a boolean/null/undefined is an interned string, both
    /// allocation-free.
    /// Coerce a value to a **String slot** (`fxToString`), metering exactly
    /// the allocation `fxToString` performs. A string is identity (no chunk);
    /// a number/bigint renders into a fresh chunk; a boolean/null/undefined is
    /// an interned string. Used where the coerced string itself is retained
    /// (e.g. `exec`'s `input`, which XS aliases to the argument string rather
    /// than copying).
    pub(super) fn to_string_slot_metered(&mut self, s: Slot) -> Slot {
        if s.kind == Kind::String {
            return s;
        }
        let units = self.to_string_units_metered(s);
        // `to_string_units_metered` already charged the render chunk; store the
        // slot without double-charging (a number's chunk was metered; the
        // boolean/null/undefined interned strings carry no chunk).
        let off = self.chunks.alloc(&units_to_be16(&units));
        Slot::of(Kind::String, Payload::String(off))
    }

    /// Primitive ToString has one representation: UTF-16 code units. A
    /// string is copied losslessly; numeric renderers produce scalar text and
    /// retain their existing conversion/allocation charges.
    pub(super) fn to_string_units_metered(&mut self, s: Slot) -> Vec<u16> {
        let bytes = match s.value {
            Payload::String(off) => return self.str_units(off),
            Payload::Integer(i) => {
                let r = i.to_string().into_bytes();
                // `fxToString`/`fxNumberToString` on a number renders into a
                // fresh chunk (`tick_chunk_new(len+1)`) and meters one
                // built-in step (`mxMeterOne`) for the conversion — measured
                // against the pin as exactly `XS_BUILTIN_METERING` over the
                // allocation.
                self.meter.tick_builtin();
                self.meter.tick_string(r.len() as u64);
                r
            }
            Payload::Number(n) => {
                let r = number_to_ecma_string(n).into_bytes();
                self.meter.tick_builtin();
                self.meter.tick_string(r.len() as u64);
                r
            }
            Payload::Boolean(bv) => {
                if bv {
                    b"true".to_vec()
                } else {
                    b"false".to_vec()
                }
            }
            Payload::None => match s.kind {
                Kind::Null => b"null".to_vec(),
                _ => b"undefined".to_vec(),
            },
            Payload::Reference(_) => Vec::new(), // unreachable: op_add rejects references
            Payload::At(..) => Vec::new(),       // unreachable: not a primitive value
            // `String(aBigInt)` — the decimal magnitude with a leading `-`.
            // `fxBigIntToString` renders into a fresh chunk; metered as a
            // number's ToString is (one built-in step + the result chunk).
            Payload::BigInt(off) => {
                let (neg, mag) = self.read_bigint(off);
                let r = bi_to_decimal(neg, &mag).into_bytes();
                self.meter.tick_builtin();
                self.meter.tick_string(r.len() as u64);
                r
            }
        };
        // Every non-string rendering above is ASCII.
        bytes.into_iter().map(u16::from).collect()
    }
}

#[cfg(test)]
mod concat_tests {
    use super::*;
    use crate::value::{ChunkArena, ChunkOffset, PageSource, CHUNK_EXTENT_BYTES};

    fn run_counting_decodes(source: &str) -> (String, usize) {
        let (code, symbols) = ironhorse_compile::compile_atoms(source).unwrap();
        let mut interp = Interp::new();
        interp.link_intrinsics(&crate::parse_symbols(&symbols));
        string_decode_instrumentation::STRING_UNITS_CALLS.with(|count| count.set(0));
        let outcome = interp.run(&code);
        assert!(outcome.completed, "{source}: {:?}", outcome.halt);
        let decodes = string_decode_instrumentation::STRING_UNITS_CALLS.with(|count| count.get());
        (outcome.result, decodes)
    }

    #[test]
    fn string_concat_copies_stored_bytes_without_decoding() {
        for (concat, expected) in [
            (
                "var s='abcdefgh', t=''; for (var i=0;i<1000;i++) t = s + 'x';",
                "abcdefghx",
            ),
            (
                "var s='abc', e='', t; for (var i=0;i<10;i++) t = (e + s) + (s + e);",
                "abcabc",
            ),
            ("var e='', t; for (var i=0;i<10;i++) t = e + e;", ""),
            (
                "var s='a\\u{1F600}', t; for (var i=0;i<1000;i++) t = s + '\\u{1F601}b';",
                "a\u{1F600}\u{1F601}b",
            ),
        ] {
            // Rendering a string completion decodes it once, so the result is
            // read in one run and the decodes are counted in another.
            assert_eq!(run_counting_decodes(&format!("{concat} t")).0, expected);
            assert_eq!(
                run_counting_decodes(&format!("{concat} 0")).1,
                0,
                "{concat}"
            );
        }
    }

    #[test]
    fn concat_into_a_reused_free_block_matches_alloc_of_the_joined_bytes() {
        // Two live payloads, then a 24-byte free block behind them.
        let mut image = Vec::new();
        for payload in [&b"ab"[..], &b"cdef"[..]] {
            image.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            image.extend_from_slice(payload);
        }
        let free_at = image.len();
        image.extend_from_slice(&u32::MAX.to_le_bytes());
        image.extend_from_slice(&24u32.to_le_bytes());
        image.resize(free_at + 24, 0xa5);
        let (a, b) = (ChunkOffset(4), ChunkOffset(10));
        let mut concat = ChunkArena::from_image(image.clone());
        let mut plain = ChunkArena::from_image(image);
        let joined = concat.alloc_concat(a, b);
        assert_eq!(joined, plain.alloc(b"abcdef"));
        assert_eq!(joined, ChunkOffset(free_at as u32 + 4));
        assert_eq!(&*concat.payload(joined), b"abcdef");
        assert_eq!(concat.raw_vec(), plain.raw_vec());
        // The split remainder is indexed alike: the next allocation lands
        // in it on both arenas.
        assert_eq!(concat.alloc_concat(a, a), plain.alloc(b"abab"));
        assert_eq!(concat.raw_vec(), plain.raw_vec());
        // Appending at the tail matches too.
        let tail = concat.alloc_concat(b, b);
        assert_eq!(tail, plain.alloc(b"cdefcdef"));
        assert_eq!(concat.raw_vec(), plain.raw_vec());
    }

    #[test]
    fn concat_faults_both_operands_on_a_lazy_arena() {
        struct Source {
            bytes: Vec<u8>,
        }
        impl PageSource for Source {
            fn slot_page(&self, _: u32) -> Vec<Slot> {
                panic!("no slot reads")
            }
            fn chunk_extent(&self, extent: u32) -> Vec<u8> {
                let start = extent as usize * CHUNK_EXTENT_BYTES as usize;
                self.bytes[start..(start + CHUNK_EXTENT_BYTES as usize).min(self.bytes.len())]
                    .to_vec()
            }
        }
        let extent = CHUNK_EXTENT_BYTES as usize;
        // Each operand's header ends one extent and its payload starts the
        // next, so reading its length does not fault its payload in.
        let mut chunks = ChunkArena::new();
        chunks.alloc(&[0; 1].repeat(extent - 8));
        let a = chunks.alloc(&units_to_be16(&[0x61, 0xd83d, 0xde00]));
        chunks.alloc(&[0; 1].repeat(extent - 14));
        let b = chunks.alloc(&units_to_be16(&[0x62; 5]));
        chunks.alloc(&[0; 1].repeat(extent * 2));
        assert_eq!([a.0 as usize, b.0 as usize], [extent, 2 * extent]);
        let bytes = chunks.raw_vec();
        let byte_size = bytes.len();
        let mut vm = Interp::new();
        vm.chunks = ChunkArena::lazy_from_parts(byte_size, std::rc::Rc::new(Source { bytes }));
        vm.concat_add(
            Slot::of(Kind::String, Payload::String(a)),
            Slot::of(Kind::String, Payload::String(b)),
        );
        let Payload::String(joined) = vm.stack.pop().unwrap().value else {
            panic!("string result")
        };
        assert_eq!(
            vm.str_units(joined),
            [0x61, 0xd83d, 0xde00, 0x62, 0x62, 0x62, 0x62, 0x62]
        );
    }
}
