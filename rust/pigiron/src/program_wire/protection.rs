//! Protected-region tables in their portable representation.
use std::collections::BTreeMap;

use crate::compiler::{strict_binding_name, Destination, Protection, Region};

use super::{
    count,
    instructions::{read_name, text_key},
    Reader, WireError, MAX_OPS,
};

const ABSENT: u32 = u32::MAX;

#[derive(Default)]
pub(super) struct WireProtection {
    regions: Vec<[u32; 7]>,
    destinations: Vec<[u32; 5]>,
}

impl WireProtection {
    pub(super) fn read(reader: &mut Reader<'_>, code_bytes: usize) -> Result<Self, WireError> {
        fn records<const WIDTH: usize>(
            reader: &mut Reader<'_>,
            code_bytes: usize,
        ) -> Result<Vec<[u32; WIDTH]>, WireError> {
            let count = reader.u32()? as usize;
            if count > code_bytes.min(MAX_OPS) {
                return Err(WireError::Bounds);
            }
            let bytes = reader.take(count * WIDTH * 4)?;
            Ok(bytes
                .chunks_exact(WIDTH * 4)
                .map(|record| {
                    std::array::from_fn(|i| {
                        u32::from_le_bytes(record[i * 4..i * 4 + 4].try_into().unwrap())
                    })
                })
                .collect())
        }
        Ok(Self {
            regions: records(reader, code_bytes)?,
            destinations: records(reader, code_bytes)?,
        })
    }

    pub(super) fn decode(
        self,
        offsets: &[u32],
        constants: &[&[u8]],
        remaining: &mut usize,
        is_async: bool,
        has_patterns: bool,
    ) -> Result<Protection, WireError> {
        if self.regions.len() > offsets.len() || self.destinations.len() > offsets.len() {
            return Err(WireError::Bounds);
        }
        let offset = |pc: u32| {
            offsets
                .binary_search(&pc)
                .map_err(|_| WireError::ControlFlow)
        };
        let optional_offset = |pc| (pc != ABSENT).then(|| offset(pc)).transpose();
        let mut tables = Protection::default();
        for [start, catch, finally, end, binding, parent, reserved] in self.regions {
            if reserved != 0 {
                return Err(WireError::Noncanonical);
            }
            let patterned_catch = binding == ABSENT && has_patterns;
            if patterned_catch && catch == ABSENT {
                return Err(WireError::Format);
            }
            let binding = if binding == 0 || patterned_catch {
                None
            } else {
                let key = constants
                    .get(binding as usize - 1)
                    .ok_or(WireError::Format)?;
                let name = read_name(key, remaining)?;
                if !strict_binding_name(&name, is_async) {
                    return Err(WireError::Format);
                }
                Some(name)
            };
            tables.regions.push(Region {
                try_entry: offset(start)?,
                catch_entry: optional_offset(catch)?,
                finally_entry: optional_offset(finally)?,
                end: offset(end)?,
                binding,
                patterned_catch,
                parent: optional_index(parent),
            });
        }
        for [target, scope, operands, completions, accumulator] in self.destinations {
            tables.destinations.push(Destination {
                offset: offset(target)?,
                scope: offset(scope)?,
                operands: operands as usize,
                completions: completions as usize,
                accumulator: optional_index(accumulator),
            });
        }
        Ok(tables)
    }
}

fn optional_index(index: u32) -> Option<usize> {
    (index != ABSENT).then_some(index as usize)
}

pub(super) fn encode(
    output: &mut Vec<u8>,
    regions: &[Region],
    destinations: &[Destination],
    offsets: &[u32],
    constants: &BTreeMap<Vec<u8>, u32>,
) {
    let offset = |index: Option<usize>| index.map_or(ABSENT, |i| offsets[i]);
    let index = |index: Option<usize>| index.map_or(ABSENT, |i| i as u32);

    count(output, regions.len());
    for region in regions {
        let binding = if region.patterned_catch {
            ABSENT
        } else {
            region
                .binding
                .as_ref()
                .map_or(0, |name| constants[&text_key(name.encode_utf16())] + 1)
        };
        for n in [
            offsets[region.try_entry],
            offset(region.catch_entry),
            offset(region.finally_entry),
            offsets[region.end],
            binding,
            index(region.parent),
            0,
        ] {
            output.extend_from_slice(&n.to_le_bytes());
        }
    }
    count(output, destinations.len());
    for dest in destinations {
        for n in [
            offsets[dest.offset],
            offsets[dest.scope],
            dest.operands as u32,
            dest.completions as u32,
            index(dest.accumulator),
        ] {
            output.extend_from_slice(&n.to_le_bytes());
        }
    }
}
