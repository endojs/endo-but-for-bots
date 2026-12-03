#![forbid(unsafe_code)]

//! The compiled Unicode 16 property data uses the Unicode License V3 notice at
//! `src/syntax/UNICODE-LICENSE.txt`, relative to the PigIron package root.

use std::cmp::Ordering;

// req: REPROP-DATA-1
mod tables;

#[derive(Clone, Copy)]
enum Family {
    GeneralCategory,
    Script,
    ScriptExtensions,
}

// req: REPROP-DATA-1
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct PropertyId(u16);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Range {
    pub first: u32,
    pub last: u32,
}

impl Range {
    const fn new(first: u32, last: u32) -> Self {
        Self { first, last }
    }
}

// req: REPROP-ALIAS-1, REPROP-QUERY-1
fn lookup<T: Copy>(spelling: &[u16], aliases: &[(&str, T)]) -> Option<T> {
    if spelling.len() > 28 {
        return None;
    }
    let index = aliases
        .binary_search_by(|(name, _)| name.bytes().map(u16::from).cmp(spelling.iter().copied()))
        .ok()?;
    Some(aliases[index].1)
}

// req: REPROP-ALIAS-1
pub fn resolve_lone(spelling: &[u16]) -> Option<PropertyId> {
    lookup(spelling, tables::CATEGORY)
        .or_else(|| lookup(spelling, tables::BINARY))
        .map(PropertyId)
}

// req: REPROP-ALIAS-1
pub fn resolve_pair(name: &[u16], value: &[u16]) -> Option<PropertyId> {
    let id = match lookup(name, tables::FAMILY)? {
        Family::GeneralCategory => lookup(value, tables::CATEGORY)?,
        Family::Script => tables::SCRIPT_OFFSET + lookup(value, tables::SCRIPT)?,
        Family::ScriptExtensions => {
            tables::SCRIPT_EXTENSIONS_OFFSET + lookup(value, tables::SCRIPT)?
        }
    };
    Some(PropertyId(id))
}

// req: REPROP-QUERY-1
pub fn ranges(property: PropertyId) -> &'static [Range] {
    let (start, count) = tables::SETS[usize::from(property.0)];
    let start = usize::from(start);
    &tables::RANGES[start..start + usize::from(count)]
}

// req: REPROP-QUERY-1
pub fn contains(property: PropertyId, code_point: u32) -> bool {
    if code_point > 0x10FFFF {
        return false;
    }
    ranges(property)
        .binary_search_by(|range| {
            if code_point < range.first {
                Ordering::Greater
            } else if code_point > range.last {
                Ordering::Less
            } else {
                Ordering::Equal
            }
        })
        .is_ok()
}
