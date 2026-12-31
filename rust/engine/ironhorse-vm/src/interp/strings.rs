//! String storage access, construction, and primitive formatting.
use super::*;

/// The joined code-unit count at or past which `concat_add` makes a rope
/// node instead of copying (designs/ironhorse-string-ropes.md § When
/// `concat_add` makes a node). A node is 20 arena bytes plus a later copy,
/// so a small result is cheaper to copy at once.
pub(crate) const ROPE_MIN_UNITS: usize = 128;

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

    /// The code-unit length of a string slot, flat or rope, with no walk:
    /// a flat string's from its chunk header, a rope's from its node.
    pub(super) fn str_slot_len(&self, s: &Slot) -> Option<usize> {
        match s.value {
            Payload::String(off) => Some(self.str_len(off)),
            Payload::Rope(node) => Some(self.chunks.rope_node(node).units as usize),
            _ => None,
        }
    }

    /// Flatten on first content read, without charging again. Copies of
    /// the slot share the result for this crank. The node stays immutable.
    pub(super) fn str_flat(&mut self, s: &mut Slot) -> crate::value::ChunkOffset {
        self.chunks.str_flat(s)
    }

    /// Normalize a copy before a payload match. Leave non-strings alone.
    /// In particular, never do this just to dispatch on the value's kind.
    #[inline]
    pub(super) fn flat_slot(&mut self, mut slot: Slot) -> Slot {
        if slot.is_rope() {
            self.str_flat(&mut slot);
        }
        slot
    }

    /// Like `str_units` for a value known to be a string.
    pub(super) fn str_slot_units(&mut self, mut slot: Slot) -> Vec<u16> {
        let off = self.str_flat(&mut slot);
        self.str_units(off)
    }

    /// A diagnostic can inspect a halted crank through &self. It cannot
    /// allocate a guest chunk or change the halt. Flatten into host memory
    /// in that case, decoding surrogate pairs across leaf boundaries.
    pub(super) fn diagnostic_units(&self, slot: Slot) -> Vec<u16> {
        match slot.value {
            Payload::String(off) => self.str_units(off),
            Payload::Rope(node) => {
                let mut units = Vec::new();
                for leaf in self.chunks.rope_leaves(node) {
                    let bytes = self.str_content(leaf);
                    units.extend(
                        bytes
                            .chunks_exact(2)
                            .map(|b| u16::from_be_bytes([b[0], b[1]])),
                    );
                }
                units
            }
            _ => unreachable!("non-string diagnostic"),
        }
    }

    /// Before admitting a checkpoint or collection, remove all live node
    /// references. Every arena write dirties its page, so walking those
    /// pages in order also avoids faulting unrelated lazy pages.
    pub(super) fn flatten_crank_strings(&mut self) {
        use crate::value::{SlotIndex, SLOTS_PER_PAGE};
        if !self.chunks.ropes_pending() {
            return;
        }
        for page in self.slots.dirty_pages() {
            let start = page * SLOTS_PER_PAGE;
            let end = start
                .saturating_add(SLOTS_PER_PAGE)
                .min(self.slots.capacity());
            for i in start..end {
                let index = SlotIndex(i);
                if self.slots.is_free_index(index) {
                    continue;
                }
                let mut slot = self.slots.get(index);
                if slot.is_rope() {
                    self.str_flat(&mut slot);
                    *self.slots.get_mut(index) = slot;
                }
            }
        }
        // The same inventory that relocates external chunk holders covers
        // arrays, Map values, saved frames and queued jobs. Its hash tables
        // have no stable order. Allocate by node offset, then rewrite, so
        // iteration order cannot affect chunk placement or a quota stop.
        let mut pending = std::collections::BTreeMap::new();
        self.visit_external_ropes(&mut |slot| {
            if let Payload::Rope(node) = slot.value {
                crate::value::preflight_host_growth(512);
                pending.insert(node.0, *slot);
            }
        });
        if !pending.is_empty() {
            for slot in pending.values_mut() {
                self.str_flat(slot);
            }
            self.visit_external_ropes(&mut |slot| {
                if let Payload::Rope(node) = slot.value {
                    slot.value = pending[&node.0].value;
                }
            });
        }
        self.chunks.finish_ropes();
    }

    /// The threshold is a parameter so tests can exercise small trees.
    #[cfg(test)]
    pub(super) fn concat_add_with_rope_threshold(&mut self, a: Slot, b: Slot, min_units: usize) {
        if !self.concat_strings(a, b, min_units) {
            self.concat_add(a, b);
        }
    }

    /// The string-operand case of `+`: both operands strings, flat or rope.
    /// Metered by the joined code-unit count, as the decoding path in
    /// `concat_add` and `fxConcatString` are, whether the result is copied
    /// or a node. Returns `false`, pushing nothing, when either operand is
    /// not a string.
    fn concat_strings(&mut self, a: Slot, b: Slot, min_units: usize) -> bool {
        let (Some(a_units), Some(b_units)) = (self.str_slot_len(&a), self.str_slot_len(&b)) else {
            return false;
        };
        let units = a_units + b_units;
        self.meter.tick_string(units as u64);
        if units >= min_units {
            // A node past the threshold (designs/ironhorse-string-ropes.md
            // § When `concat_add` makes a node). The empty operand returns
            // the other unchanged, as XS does.
            if a_units == 0 {
                self.push(b);
                return true;
            }
            if b_units == 0 {
                self.push(a);
                return true;
            }
            // Even a shared tree must describe a representable string.
            // Bound the length before narrowing it or walking any leaves.
            let ceiling = self
                .chunks
                .ceiling()
                .saturating_sub(crate::value::CHUNK_HEADER);
            if units > ceiling / 2 {
                crate::value::heap_exhausted();
            }
            let child = |s: &Slot| match s.value {
                Payload::String(off) => (off, false, 0u8),
                Payload::Rope(off) => (off, true, self.chunks.rope_node(off).depth),
                _ => unreachable!(),
            };
            let (left, left_is_node, left_depth) = child(&a);
            let (right, right_is_node, right_depth) = child(&b);
            let node = self.chunks.alloc_rope_node(crate::value::RopeNode {
                left,
                right,
                units: u32::try_from(units).expect("chunk:address-space-exhausted"),
                depth: left_depth.max(right_depth).saturating_add(1),
                left_is_node,
                right_is_node,
            });
            self.push(Slot::of(Kind::String, Payload::Rope(node)));
            return true;
        }
        // Both payloads are UTF-16BE, so the joined string is their byte
        // concatenation: copy arena to arena without decoding.
        let (mut a, mut b) = (a, b);
        let (a, b) = (self.str_flat(&mut a), self.str_flat(&mut b));
        let off = self.chunks.alloc_concat(a, b);
        self.push(Slot::of(Kind::String, Payload::String(off)));
        true
    }

    /// String `+`: `ToString` both operands and concatenate, metering
    /// exactly at XS's sites — a `ToString` of a number allocates its
    /// rendered chunk (`tick_chunk_new(len+1)`; `ToString` of a
    /// string/boolean/null/undefined is an interned or identity no-op with
    /// no allocation), and `fxConcatString` allocates the joined chunk
    /// `fxNewChunk(aSize + bSize + 1)`. The result is a new heap String,
    /// flat below [`ROPE_MIN_UNITS`] and a rope node at or past it.
    pub(super) fn concat_add(&mut self, a: Slot, b: Slot) {
        if self.concat_strings(a, b, ROPE_MIN_UNITS) {
            return;
        }
        // A mixed addition must not decode a growing string prefix each
        // time. Render only the other operand, at the original meter sites.
        let a = self.to_string_slot_metered(a);
        let b = self.to_string_slot_metered(b);
        self.concat_strings(a, b, ROPE_MIN_UNITS);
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
            Payload::String(_) | Payload::Rope(_) => return self.str_slot_units(s),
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
    use crate::value::{ChunkArena, ChunkOffset, PageSource, RopeNode, CHUNK_EXTENT_BYTES};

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

    fn string_slot(vm: &mut Interp, units: &[u16]) -> Slot {
        let off = vm.chunks.alloc(&units_to_be16(units));
        Slot::of(Kind::String, Payload::String(off))
    }

    fn decodes() -> usize {
        string_decode_instrumentation::STRING_UNITS_CALLS.with(|count| count.get())
    }

    #[test]
    fn rope_mixed_additions_and_reads_keep_utf16_units() {
        let (result, _) = run_counting_decodes(
            r"var s=''; for(var i=0;i<32768;i++) s+=1;
              var t=s+'\ud83d'+'\ude00'+'\ud800';
              var k=['1'.repeat(32768),'\ud83d\ude00\ud800'].join('');
              var o={}; o[k]=42;
              var switched=false; switch(t){case k: switched=true;}
              [switched,t==k,t[32770].charCodeAt(0),o[t],t in o,
               [k].indexOf(t),[t].includes(k),new Set([k]).has(t),
               Symbol.for(t)===Symbol.for(k)].join('|')",
        );
        assert_eq!(result, "true|true|55296|42|true|0|true|true|true");
    }

    #[test]
    fn rope_throw_renders_across_a_surrogate_boundary() {
        let (code, symbols) = ironhorse_compile::compile_atoms(
            r"var s=''; for(var i=0;i<32768;i++) s+='x';
              throw s+'\ud83d'+'\ude00'",
        )
        .unwrap();
        let mut vm = Interp::new();
        vm.link_intrinsics(&crate::parse_symbols(&symbols));
        let outcome = vm.run(&code);
        let expected = format!("{}😀", "x".repeat(32768));
        assert_eq!(outcome.halt.thrown_rendering(), Some(expected.as_str()));
        assert!(!vm.is_quiescent());
    }

    #[test]
    fn rope_chunks_are_flat_before_collection() {
        let (code, symbols) = ironhorse_compile::compile_atoms(
            "var s=''; for(var i=0;i<32768;i++) s+='x'; var a=[s+'y']; s[0]",
        )
        .unwrap();
        let mut vm = Interp::new();
        let code = vm
            .relink_crank(&code, &crate::parse_symbols(&symbols))
            .unwrap();
        for _ in 0..2 {
            let before = vm.chunks.byte_size();
            let outcome = vm.run(&code);
            assert!(outcome.completed, "{:?}", outcome.halt);
            assert_eq!(outcome.result, "x");
            assert!(vm.slots.records_iter().all(|slot| !slot.is_rope()));
            // A node and a one-unit leaf per append, two final flat
            // strings, and room for the initial flat prefix and setup.
            assert!(vm.chunks.byte_size() - before < 2 * 1024 * 1024);
            vm.collect_garbage().unwrap();
            assert_eq!(
                vm.global_string("a").unwrap(),
                format!("{}y", "x".repeat(32768))
            );
        }
    }

    #[test]
    fn rope_index_loop_reads_copies_of_the_same_binding() {
        let (result, _) = run_counting_decodes(
            "var s=''; for(var i=0;i<32768;i++) s+='x'; s+=s; var sum=0; \
             for(var i=0;i<4096;i++) sum+=s.charCodeAt(i); sum",
        );
        assert_eq!(result, "491520");
    }

    #[test]
    fn rope_append_preserves_length_and_every_unit() {
        for n in [65_536, 1_048_576] {
            let source = format!(
                "var s=''; for(var i=0;i<{n};i++) s += (i%2 ? 'b' : 'a'); \
                 s.length === {n} ? s : 'wrong length'"
            );
            let (actual, _) = run_counting_decodes(&source);
            let expected = "ab".repeat(n / 2);
            assert_eq!(actual.len(), n);
            assert!(actual == expected);
        }
    }

    #[test]
    fn rope_content_reads_agree_with_a_flat_string() {
        // Keep the original binding live across reads of its copies. The
        // last unit distinguishes the two otherwise identical prefixes.
        let (result, _) = run_counting_decodes(
            "var s=''; for(var i=0;i<65535;i++) s+='x'; s+='y'; \
             var flat=['x'.repeat(65535),'y'].join(''); var o={}; o[s]=42; \
             var m=new Map(); m.set(s, 43); \
             [s === flat, s !== flat.slice(1), s < 'z', s.charCodeAt(65535), \
              o[flat], JSON.stringify(s).slice(-2), /xy$/.exec(s)[0], \
              m.get(flat), m.get(s), new String(s)[65535]].join('|')",
        );
        assert_eq!(result, "true|true|true|121|42|y\"|xy|43|43|y");
    }

    #[test]
    fn rope_length_and_strict_length_mismatch_allocate_nothing() {
        let mut vm = Interp::new();
        let part = string_slot(&mut vm, &[0x78; 256]);
        vm.concat_add(part, part);
        let rope = vm.stack.pop().unwrap();
        assert!(rope.is_rope());
        let before = vm.chunks.byte_size();
        string_decode_instrumentation::STRING_UNITS_CALLS.with(|count| count.set(0));
        assert_eq!(vm.str_slot_len(&rope), Some(512));
        assert!(!vm.strict_equal(&rope, &part));
        assert_eq!(vm.chunks.byte_size(), before);
        assert_eq!(decodes(), 0);

        let (mut first, mut second) = (rope, rope);
        let flat = vm.str_flat(&mut first);
        assert_eq!(vm.str_flat(&mut second), flat);
        assert_eq!(vm.chunks.byte_size() - before, 4 + 2 * 512);
    }

    #[test]
    fn rope_boundary_refusal_keeps_collection_closed() {
        let mut vm = Interp::new();
        let (code, symbols) = ironhorse_compile::compile_atoms("0").unwrap();
        vm.link_intrinsics(&crate::parse_symbols(&symbols));
        let part = string_slot(&mut vm, &[0x78; 4096]);
        vm.concat_add(part, part);
        let rope = vm.stack.pop().unwrap();
        vm.slots.alloc(rope);
        vm.set_chunk_ceiling(vm.chunks.byte_size() + 1024).unwrap();
        assert_eq!(vm.run(&code).halt, Halt::HeapExhausted);
        assert!(!vm.is_quiescent());
        assert_eq!(
            vm.collect_garbage(),
            Err(crate::gc::GcAdmissionError::NotQuiescent)
        );
    }

    #[test]
    fn rope_node_round_trips_through_the_arena() {
        let node = RopeNode {
            left: ChunkOffset(4),
            right: ChunkOffset(0x0102_0304),
            units: 300_000,
            depth: 7,
            left_is_node: false,
            right_is_node: true,
        };
        let mut chunks = ChunkArena::new();
        let before = chunks.byte_size();
        let off = chunks.alloc_rope_node(node);
        // Header plus the 16-byte payload, the design's 20 arena bytes.
        assert_eq!(chunks.byte_size() - before, 20);
        assert_eq!(chunks.rope_node(off), node);
        assert_eq!(chunks.payload(off)[15], 0);
    }

    #[test]
    fn joining_n_leaves_lands_where_alloc_of_the_joined_bytes_lands() {
        // Three live payloads, then a 32-byte free block behind them.
        let mut image = Vec::new();
        for payload in [&b"ab"[..], &b"cdef"[..], &b"gh"[..]] {
            image.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            image.extend_from_slice(payload);
        }
        let free_at = image.len();
        image.extend_from_slice(&u32::MAX.to_le_bytes());
        image.extend_from_slice(&32u32.to_le_bytes());
        image.resize(free_at + 32, 0xa5);
        let (a, b, c) = (ChunkOffset(4), ChunkOffset(10), ChunkOffset(18));
        let mut joined = ChunkArena::from_image(image.clone());
        let mut plain = ChunkArena::from_image(image);
        let flat = joined.alloc_joined(&[a, b, c, a]);
        assert_eq!(flat, plain.alloc(b"abcdefghab"));
        assert_eq!(flat, ChunkOffset(free_at as u32 + 4));
        assert_eq!(&*joined.payload(flat), b"abcdefghab");
        assert_eq!(joined.raw_vec(), plain.raw_vec());
        // The remainder is indexed alike, and the tail matches too.
        assert_eq!(joined.alloc_joined(&[c, b]), plain.alloc(b"ghcdef"));
        assert_eq!(joined.raw_vec(), plain.raw_vec());
        assert_eq!(
            joined.alloc_joined(&[a, a, a, a, a]),
            plain.alloc(b"ababababab")
        );
        assert_eq!(joined.raw_vec(), plain.raw_vec());
    }

    #[test]
    fn concat_past_the_threshold_makes_a_node_and_flattens_in_order() {
        let mut vm = Interp::new();
        let ab = string_slot(&mut vm, &[0x61, 0x62]);
        let cd = string_slot(&mut vm, &[0x63, 0x64]);
        let ef = string_slot(&mut vm, &[0x65, 0x66]);
        let gh = string_slot(&mut vm, &[0x67, 0x68]);
        string_decode_instrumentation::STRING_UNITS_CALLS.with(|count| count.set(0));
        let before = vm.chunks.byte_size();
        let meter_before = vm.meter_index();
        vm.concat_add_with_rope_threshold(ab, cd, 4);
        let abcd = vm.stack.pop().unwrap();
        let Payload::Rope(node) = abcd.value else {
            panic!("a rope past the threshold, got {:?}", abcd.value)
        };
        assert_eq!(abcd.kind, Kind::String);
        // One 20-byte node, no copy of the code units.
        assert_eq!(vm.chunks.byte_size() - before, 20);
        assert_eq!(vm.chunks.rope_node(node).depth, 1);
        // `length` reads the node, no walk, no decode.
        assert_eq!(vm.str_slot_len(&abcd), Some(4));
        assert_eq!(decodes(), 0);
        // Metered as the copy is: the joined code-unit count.
        let mut plain = Interp::new();
        let p = string_slot(&mut plain, &[0x61, 0x62]);
        let q = string_slot(&mut plain, &[0x63, 0x64]);
        let plain_before = plain.meter_index();
        plain.concat_add(p, q);
        assert_eq!(
            vm.meter_index() - meter_before,
            plain.meter_index() - plain_before
        );

        // A rope of ropes: both operands nodes, flattened in order.
        vm.concat_add_with_rope_threshold(ef, gh, 4);
        let efgh = vm.stack.pop().unwrap();
        vm.concat_add_with_rope_threshold(abcd, efgh, 4);
        let mut all = vm.stack.pop().unwrap();
        let Payload::Rope(root) = all.value else {
            panic!("a rope of ropes")
        };
        let root_node = vm.chunks.rope_node(root);
        assert_eq!((root_node.depth, root_node.units), (2, 8));
        assert!(root_node.left_is_node && root_node.right_is_node);
        assert_eq!(vm.str_slot_len(&all), Some(8));
        let flat = vm.str_flat(&mut all);
        assert_eq!(all.value, Payload::String(flat));
        assert_eq!(
            vm.str_units(flat),
            [0x61, 0x62, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68]
        );
        // Flat now: a second `str_flat` is the identity.
        assert_eq!(vm.str_flat(&mut all), flat);
        // A left-deep chain of mixed children (`s += 'x'`) flattens in order.
        let mut s = string_slot(&mut vm, &[0x30, 0x31, 0x32, 0x33]);
        for i in 0..100u16 {
            let x = string_slot(&mut vm, &[0x61 + (i % 26)]);
            vm.concat_add_with_rope_threshold(s, x, 4);
            s = vm.stack.pop().unwrap();
        }
        assert_eq!(vm.str_slot_len(&s), Some(104));
        let mut expected: Vec<u16> = vec![0x30, 0x31, 0x32, 0x33];
        expected.extend((0..100u16).map(|i| 0x61 + (i % 26)));
        let flat = vm.str_flat(&mut s);
        assert_eq!(vm.str_units(flat), expected);
        // `to_string_units_metered` of a rope flattens too.
        vm.concat_add_with_rope_threshold(ab, cd, 4);
        let rope = vm.stack.pop().unwrap();
        assert_eq!(vm.to_string_units_metered(rope), [0x61, 0x62, 0x63, 0x64]);
    }

    #[test]
    fn the_empty_operand_returns_the_other_past_the_threshold() {
        let mut vm = Interp::new();
        let abcd = string_slot(&mut vm, &[0x61, 0x62, 0x63, 0x64]);
        let empty = string_slot(&mut vm, &[]);
        let before = vm.chunks.byte_size();
        vm.concat_add_with_rope_threshold(empty, abcd, 4);
        assert_eq!(vm.stack.pop().unwrap(), abcd);
        vm.concat_add_with_rope_threshold(abcd, empty, 4);
        assert_eq!(vm.stack.pop().unwrap(), abcd);
        assert_eq!(vm.chunks.byte_size(), before);
    }

    #[test]
    fn concat_below_the_threshold_copies_flat_and_flattens_rope_operands() {
        let mut vm = Interp::new();
        let ab = string_slot(&mut vm, &[0x61, 0x62]);
        let cd = string_slot(&mut vm, &[0x63, 0x64]);
        vm.concat_add_with_rope_threshold(ab, cd, 4);
        let rope = vm.stack.pop().unwrap();
        assert!(rope.is_rope());
        // Below the production threshold the
        // result is a flat copy whichever shape the operands have.
        vm.concat_add(rope, ab);
        let flat = vm.stack.pop().unwrap();
        let Payload::String(off) = flat.value else {
            panic!("flat below the threshold")
        };
        assert_eq!(vm.str_units(off), [0x61, 0x62, 0x63, 0x64, 0x61, 0x62]);
        // A long `+` takes the production rope path.
        let long = string_slot(&mut vm, &[0x78; 4096]);
        vm.concat_add(long, long);
        assert!(vm.stack.pop().unwrap().is_rope());
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "gc: rope string")]
    fn gc_refuses_a_rope_in_the_slot_arena() {
        let mut heap = crate::gc::Heap::new();
        let a = heap.chunks.alloc(&units_to_be16(&[0x61; 4]));
        let b = heap.chunks.alloc(&units_to_be16(&[0x62; 4]));
        let node = heap.chunks.alloc_rope_node(RopeNode {
            left: a,
            right: b,
            units: 8,
            depth: 1,
            left_is_node: false,
            right_is_node: false,
        });
        let root = heap
            .slots
            .alloc(Slot::of(Kind::String, Payload::Rope(node)));
        heap.collect(&[root]);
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
