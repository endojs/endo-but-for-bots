#![forbid(unsafe_code)]

//! Unicode 16 case tables use the Unicode License V3 notice in
//! `src/syntax/UNICODE-LICENSE.txt`, relative to the PigIron package root.

use pigiron_regexp_matcher::{Canonicalize16, Mode};

type Forward = &'static [(u32, u32)];
type Reverse = &'static [(u32, usize, [u32; 4])];

mod tables;

#[derive(Clone, Copy, Debug, Default)]
pub struct Unicode16;

// req: RECASE-COST-1
fn lookup<T>(rows: &[T], input: u32, key: impl Fn(&T) -> u32) -> Option<&T> {
    let mut low = 0;
    let mut high = rows.len();
    while low < high {
        let mid = low + (high - low) / 2;
        let row = &rows[mid];
        match key(row).cmp(&input) {
            core::cmp::Ordering::Less => low = mid + 1,
            core::cmp::Ordering::Equal => return Some(row),
            core::cmp::Ordering::Greater => high = mid,
        }
    }
    None
}

impl Canonicalize16 for Unicode16 {
    fn canonicalize(&self, mode: Mode, ch: u32) -> u32 {
        let forward = match mode {
            // req: RECASE-UNIT-1
            Mode::Unit => tables::UNIT_FORWARD,
            // req: RECASE-UNICODE-1
            Mode::Unicode => tables::UNICODE_FORWARD,
        };
        lookup(forward, ch, |row| row.0).map_or(ch, |row| row.1)
    }

    // req: RECASE-VARIANTS-1
    fn variants(&self, mode: Mode, ch: u32, out: &mut [u32; 4]) -> usize {
        let representative = self.canonicalize(mode, ch);
        let reverse = match mode {
            Mode::Unit => tables::UNIT_REVERSE,
            Mode::Unicode => tables::UNICODE_REVERSE,
        };
        if let Some((_, count, members)) = lookup(reverse, representative, |row| row.0) {
            out[..*count].copy_from_slice(&members[..*count]);
            *count
        } else {
            out[0] = ch;
            1
        }
    }
}
