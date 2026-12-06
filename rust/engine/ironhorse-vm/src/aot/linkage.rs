//! Read-only linkage and entry lookup for verified portable code.

use super::{Refusal, VerifiedScript};
use crate::{opcode, parse_symbols_checked, Interp, SymbolName};

const HEADER_BYTES: usize = 8;
const ENTRY_BYTES: usize = 20;
const CAPTURE_BYTES: usize = 8;

/// The source of a captured cell in its immediate lexical parent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureSource {
    Local(u16),
    Imported(u16),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClosureCapture {
    pub source_entry: u16,
    pub source: CaptureSource,
}

/// One entry in an artifact whose metadata passed bytecode verification.
#[derive(Debug, Clone, Copy)]
pub struct ClosureEntry<'a> {
    pub index: u16,
    pub start: u32,
    pub end: u32,
    pub parent: Option<u16>,
    pub local_count: u16,
    captures: &'a [u8],
}

impl ClosureEntry<'_> {
    /// Captures appear in the order in which the VM imports the references.
    pub fn captures(&self) -> impl ExactSizeIterator<Item = ClosureCapture> + '_ {
        self.captures.chunks_exact(CAPTURE_BYTES).map(|row| {
            let ordinal = field16(row, 6);
            ClosureCapture {
                source_entry: field16(row, 2),
                source: match row[4] {
                    0 => CaptureSource::Local(ordinal),
                    1 => CaptureSource::Imported(ordinal),
                    _ => unreachable!("verified capture kind"),
                },
            }
        })
    }
}

pub(super) fn field16(record: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(record[offset..offset + 2].try_into().expect("verified u16"))
}

pub(super) fn field32(record: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(record[offset..offset + 4].try_into().expect("verified u32"))
}

// Callers hold verified sections. Compare against the existing symbol table without
// running the mutating crank linker, which can install globals or append names.
pub(super) fn restored_code(
    code: &[u8],
    symbols: &[u8],
    restored_names: &[SymbolName],
) -> Result<Vec<u8>, Refusal> {
    if restored_names.len() > usize::from(u16::MAX) {
        return Err(Refusal::Limit);
    }
    let names = parse_symbols_checked(symbols).map_err(|_| Refusal::Malformed)?;
    let first = Interp::first_relink_ids(restored_names, &names);
    let ids = names
        .iter()
        .map(|name| {
            first
                .get(name)
                .copied()
                .flatten()
                .ok_or(Refusal::Incompatible)
        })
        .collect::<Result<Vec<_>, _>>()?;
    opcode::remap_ids(code, |id| match id {
        0 => Some(0),
        n => ids.get(usize::from(n - 1)).copied(),
    })
    .ok_or(Refusal::Malformed)
}

pub(super) fn entry(metadata: &[u8], index: u16) -> Option<ClosureEntry<'_>> {
    let count = field16(metadata, 0);
    if index >= count {
        return None;
    }
    let row = &metadata[HEADER_BYTES + usize::from(index) * ENTRY_BYTES..];
    let parent = field16(row, 8);
    let first = HEADER_BYTES
        + usize::from(count) * ENTRY_BYTES
        + usize::from(field16(row, 16)) * CAPTURE_BYTES;
    let len = usize::from(field16(row, 12)) * CAPTURE_BYTES;
    Some(ClosureEntry {
        index,
        start: field32(row, 0),
        end: field32(row, 4),
        parent: (parent != u16::MAX).then_some(parent),
        local_count: field16(row, 10),
        captures: &metadata[first..first + len],
    })
}

pub(super) fn entry_for_body(metadata: &[u8], start: u64, len: u64) -> Option<ClosureEntry<'_>> {
    let end = u32::try_from(start.checked_add(len)?).ok()?;
    let start = u32::try_from(start).ok()?;
    // The verifier emits rows in strictly increasing byte offset order.
    // Entry zero denotes the Script and can never be a stored function body.
    let mut lo = 1;
    let mut hi = field16(metadata, 0);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let candidate = entry(metadata, mid)?;
        match candidate.start.cmp(&start) {
            core::cmp::Ordering::Less => lo = mid + 1,
            core::cmp::Ordering::Greater => hi = mid,
            core::cmp::Ordering::Equal => return (candidate.end == end).then_some(candidate),
        }
    }
    None
}

impl<'wire, P> VerifiedScript<'wire, P> {
    /// Reproduce linkage against authoritative restored names without changing the VM.
    pub fn restore_linked(&self, restored_names: &[SymbolName]) -> Result<Vec<u8>, Refusal> {
        restored_code(self.code, self.symbols, restored_names)
    }

    pub fn entry(&self, index: u16) -> Option<ClosureEntry<'wire>> {
        entry(self.metadata, index)
    }

    pub fn entry_for_body(&self, start: u64, len: u64) -> Option<ClosureEntry<'wire>> {
        entry_for_body(self.metadata, start, len)
    }
}
