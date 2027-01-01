//! Decoder for the XS script `symbols` atom (the `SYMB` payload the
//! oracle shim hands back alongside the bytecode).
//!
//! The interpreter resolves a variable/property name by its 16-bit symbol
//! **id**, but those ids are the XS compiler's *program-local* numbering,
//! assigned compactly per compilation (the first referenced name is id 1,
//! the next id 2, …). A built-in name like `Object` therefore has no fixed
//! id ironhorse could hard-code — it is whatever the compiler assigned it in
//! *this* program. The symbols atom is the id→name table that lets ironhorse
//! relink: bind the intrinsic named `Object` to the id the program uses
//! (design § test262 conformance — the corpus/oracle share one symbol
//! numbering, and ironhorse binds intrinsics against the program's).
//!
//! Wire format (little-endian, no atom header — the shim strips it):
//! a 2-byte count, then that-many-minus-one NUL-terminated CESU-8 strings
//! (id 0 is XS's reserved `XS_NO_ID`, so the first string is id 1). The
//! returned vector is indexed 0-based, so `names[k]` is the name of symbol
//! id `k + 1`.

pub use ironhorse_text::SymbolName;

/// The id table. It is probed by text whenever the engine turns a key back
/// into an id, so it hashes with [`NameHash`] rather than SipHash. It is
/// never iterated, so the hasher decides nothing observable.
type Table = std::collections::HashMap<SymbolName, u16, NameHash>;

#[derive(Clone, Default)]
pub(crate) struct SymbolIds(Table);

/// Builds [`NameHasher`]s. It has no seed: a name hashes the same in every
/// table and every process. A guest chooses its own names and so can make
/// its own lookups collide, but only its own, at most 65,535 of them, and
/// every probe is metered dispatch work.
#[derive(Clone, Copy, Default)]
pub(crate) struct NameHash;

impl std::hash::BuildHasher for NameHash {
    type Hasher = NameHasher;
    fn build_hasher(&self) -> NameHasher {
        NameHasher(0)
    }
}

/// Folds bytes eight at a time with a rotate, an exclusive or and a
/// multiply, then the tail byte by byte.
pub(crate) struct NameHasher(u64);

impl NameHasher {
    fn fold(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

impl std::hash::Hasher for NameHasher {
    fn write(&mut self, bytes: &[u8]) {
        let mut words = bytes.chunks_exact(8);
        for word in &mut words {
            let mut eight = [0; 8];
            eight.copy_from_slice(word);
            self.fold(u64::from_le_bytes(eight));
        }
        for &byte in words.remainder() {
            self.fold(u64::from(byte));
        }
    }
    fn write_u8(&mut self, n: u8) {
        self.fold(u64::from(n));
    }
    fn write_usize(&mut self, n: usize) {
        self.fold(n as u64);
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

/// A name [`SymbolIds`] can look up. Text whose encoding is its UTF-8 is
/// looked up by those bytes, without building a [`SymbolName`].
pub(crate) trait SymbolKey {
    fn find_in<'a>(&self, ids: &'a Table) -> Option<&'a u16>;
}
impl SymbolKey for str {
    fn find_in<'a>(&self, ids: &'a Table) -> Option<&'a u16> {
        match SymbolName::encoding_of(self) {
            Some(encoding) => ids.get(encoding),
            None => ids.get(&SymbolName::from(self)),
        }
    }
}
impl SymbolKey for String {
    fn find_in<'a>(&self, ids: &'a Table) -> Option<&'a u16> {
        self.as_str().find_in(ids)
    }
}
impl SymbolKey for SymbolName {
    fn find_in<'a>(&self, ids: &'a Table) -> Option<&'a u16> {
        ids.get(self)
    }
}
impl<T: SymbolKey + ?Sized> SymbolKey for &T {
    fn find_in<'a>(&self, ids: &'a Table) -> Option<&'a u16> {
        (**self).find_in(ids)
    }
}

impl SymbolIds {
    // Out of line, as it was when it built the name: inlined, the hash
    // state joins the frame of every caller, recursive property paths
    // included (`benches/stack_height.py`).
    #[inline(never)]
    pub fn get(&self, name: impl SymbolKey) -> Option<&u16> {
        name.find_in(&self.0)
    }
    pub fn contains_key(&self, name: impl SymbolKey) -> bool {
        self.get(name).is_some()
    }
    pub fn insert(&mut self, name: impl Into<SymbolName>, id: u16) -> Option<u16> {
        self.0.insert(name.into(), id)
    }
    pub fn entry(
        &mut self,
        name: SymbolName,
    ) -> std::collections::hash_map::Entry<'_, SymbolName, u16> {
        self.0.entry(name)
    }
}

/// Decode trusted symbols for tooling. Malformed atoms produce no names.
/// Use `parse_symbols_checked` at execution boundaries to report malformed input.
pub fn parse_symbols(atom: &[u8]) -> Vec<SymbolName> {
    parse_symbols_checked(atom).unwrap_or_default()
}

/// Decode a complete XS symbol atom without replacing any code unit.
pub fn parse_symbols_checked(atom: &[u8]) -> Result<Vec<SymbolName>, crate::Halt> {
    let invalid = || crate::Halt::Decode(crate::DecodeError::InvalidSymbols);
    if atom.is_empty() {
        return Ok(Vec::new());
    }
    let header: [u8; 2] = atom
        .get(..2)
        .ok_or_else(invalid)?
        .try_into()
        .map_err(|_| invalid())?;
    let count = u16::from_le_bytes(header)
        .checked_sub(1)
        .ok_or_else(invalid)? as usize;
    let mut names = Vec::new();
    let mut rest = &atom[2..];
    for _ in 0..count {
        let end = rest.iter().position(|&b| b == 0).ok_or_else(invalid)?;
        names.push(SymbolName::from_cesu8(&rest[..end]).ok_or_else(invalid)?);
        rest = &rest[end + 1..];
    }
    if !rest.is_empty() {
        return Err(invalid());
    }
    Ok(names)
}

pub(crate) fn decode_refusal(halt: crate::Halt) -> crate::RunOutcome {
    crate::RunOutcome {
        unhandled_rejection: None,
        meter_raw_this_run: 0,
        computrons_this_run: 0,
        dispatched_this_run: 0,
        completed: false,
        result: String::new(),
        coercion_error: None,
        host_render_halt: None,
        computrons: 0,
        dispatched: 0,
        meter_raw: 0,
        halt,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_symbol_is_id_one() {
        // `02 00 'O' 'b' 'j' 'e' 'c' 't' 00` — count 2 (id 0 reserved +
        // one real symbol), the name "Object" as id 1.
        let atom = [0x02, 0x00, b'O', b'b', b'j', b'e', b'c', b't', 0x00];
        let names = parse_symbols(&atom);
        assert_eq!(names, vec![SymbolName::from("Object")]);
        // names[0] is id 1.
    }

    #[test]
    fn two_symbols_number_in_order() {
        // `03 00 'f' 'o' 'o' 00 'O' 'b' 'j' 'e' 'c' 't' 00`.
        let atom = [
            0x03, 0x00, b'f', b'o', b'o', 0x00, b'O', b'b', b'j', b'e', b'c', b't', 0x00,
        ];
        let names = parse_symbols(&atom);
        assert_eq!(
            names,
            vec![SymbolName::from("foo"), SymbolName::from("Object")]
        );
    }

    #[test]
    fn text_finds_the_name_it_spells() {
        let spellings = ["length", "é", "", "\0", "😀", "a\0😀z"];
        let mut ids = SymbolIds::default();
        for (id, text) in (1..).zip(spellings) {
            ids.insert(text, id);
        }
        for (id, text) in (1..).zip(spellings) {
            assert_eq!(ids.get(text), Some(&id), "{text:?}");
            assert_eq!(ids.get(text.to_string()), Some(&id), "{text:?}");
            let name = SymbolName::from(text);
            assert_eq!(ids.get(&name), Some(&id), "{text:?}");
            assert_eq!(ids.get(name), Some(&id), "{text:?}");
        }
        assert_eq!(ids.get("lengt"), None);
        assert!(!ids.contains_key("\0\0"));
    }

    fn name_hash(builder: NameHash, name: &SymbolName) -> u64 {
        std::hash::BuildHasher::hash_one(&builder, name)
    }

    #[test]
    fn a_name_hashes_the_same_from_every_builder() {
        // With the default `RandomState` two builders have different seeds.
        let name = SymbolName::from("getCount");
        assert_eq!(
            name_hash(NameHash, &name),
            name_hash(NameHash::default(), &name)
        );
    }

    #[test]
    fn names_hash_apart() {
        // The global names and the most common property names of the
        // ECMAScript intrinsics.
        let intrinsics = "\
            AggregateError Array ArrayBuffer Atomics BigInt BigInt64Array \
            BigUint64Array Boolean DataView Date Error EvalError \
            FinalizationRegistry Float32Array Float64Array Function Int16Array \
            Int32Array Int8Array Iterator JSON Map Math Number Object Promise Proxy \
            RangeError ReferenceError Reflect RegExp Set SharedArrayBuffer String \
            Symbol SyntaxError TypeError URIError Uint16Array Uint32Array Uint8Array \
            Uint8ClampedArray WeakMap WeakRef WeakSet globalThis harden lockdown \
            decodeURI decodeURIComponent encodeURI encodeURIComponent escape eval \
            isFinite isNaN parseFloat parseInt unescape Infinity NaN undefined \
            constructor prototype length name toString valueOf hasOwnProperty \
            isPrototypeOf propertyIsEnumerable toLocaleString __proto__ apply bind \
            call get set has delete add clear entries keys values forEach map filter \
            reduce push pop shift unshift slice splice concat join indexOf then \
            catch finally resolve reject all race freeze isFrozen defineProperty \
            getOwnPropertyDescriptor getPrototypeOf setPrototypeOf ownKeys next \
            return throw done value writable enumerable configurable";
        let names: Vec<SymbolName> = (0..65_535)
            .map(|n| SymbolName::from(format!("n{n}").as_str()))
            .chain(intrinsics.split_whitespace().map(SymbolName::from))
            .collect();
        let hashes: std::collections::BTreeSet<u64> =
            names.iter().map(|name| name_hash(NameHash, name)).collect();
        assert!(
            hashes.len() * 1000 >= names.len() * 999,
            "{} distinct hashes of {} names",
            hashes.len(),
            names.len()
        );
    }

    #[test]
    fn every_spelling_finds_the_same_id() {
        let lone = SymbolName::from_units(&[0x61, 0xd800, 0x62]);
        let mut ids = SymbolIds::default();
        ids.insert(lone.clone(), 1);
        assert_eq!(ids.get(&lone), Some(&1));
        assert_eq!(
            ids.get(SymbolName::from_units(&[0x61, 0xd800, 0x62])),
            Some(&1)
        );
        let spellings = [
            "\u{0}",
            "\u{1F600}",
            "getCount",
            "x\u{0}\u{1F600}y",
            "abcdefghijklmnop",
        ];
        for (id, text) in (2..).zip(spellings) {
            ids.insert(text, id);
        }
        for (id, text) in (2..).zip(spellings) {
            let name = SymbolName::from(text);
            assert_eq!(ids.get(text), Some(&id), "{text:?}");
            assert_eq!(ids.get(text.to_string()), Some(&id), "{text:?}");
            assert_eq!(ids.get(&name), Some(&id), "{text:?}");
            assert_eq!(ids.get(name), Some(&id), "{text:?}");
        }
    }

    #[test]
    fn empty_atom_is_no_symbols() {
        assert!(parse_symbols(&[]).is_empty());
        assert!(parse_symbols(&[0x00]).is_empty());
        assert!(parse_symbols(&[0x02, 0x00]).is_empty());
    }
}
