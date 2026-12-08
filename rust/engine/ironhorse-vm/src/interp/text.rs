//! UTF-16 storage, CESU-8 decoding, and admitted Unicode transformations.

use super::{Halt, Interp, Step};

/// Decode a string value's stored **UTF-16 big-endian** payload into its
/// code units. A trailing odd byte (never produced by the store path) is
/// ignored. This is the inverse of [`units_to_be16`].
pub(super) fn be16_to_units(content: &[u8]) -> Vec<u16> {
    content
        .chunks_exact(2)
        .map(|p| u16::from_be_bytes([p[0], p[1]]))
        .collect()
}

/// Encode code `units` to the stored **UTF-16 big-endian** payload (2 bytes
/// per unit). Big-endian so a byte-lexicographic compare of two payloads
/// equals their code-unit ordering (the ECMAScript string relation).
///
/// The buffer is reserved fallibly: every guest string is copied through
/// here, whole, on its way into the chunk arena, so on a host that caps
/// memory this is often the first allocation to fail. Its failure is
/// the host's ([`crate::value::host_allocation_failed`]), never the
/// ceiling's, which admitted the string before it was built.
pub(super) fn units_to_be16(units: &[u16]) -> Vec<u8> {
    let mut out = Vec::new();
    if out.try_reserve_exact(units.len() * 2).is_err() {
        crate::value::host_allocation_failed();
    }
    for &u in units {
        out.extend_from_slice(&u.to_be_bytes());
    }
    out
}

/// Apply locale-insensitive Unicode case conversion to a JavaScript UTF-16
/// string. Valid scalar runs go through Rust's whole-string mapping so
/// context-sensitive SpecialCasing rules see their neighbors. An unpaired
/// surrogate is a Unicode code point in ECMAScript string iteration but not a
/// Rust `char`; it maps to itself and acts as a boundary between scalar runs.
pub(super) fn unicode_case_convert_utf16(
    vm: &mut Interp,
    units: &[u16],
    upper: bool,
) -> Result<Vec<u16>, Step> {
    let mut output_units = 0u64;
    let mut output_bytes = 0usize;
    for decoded in char::decode_utf16(units.iter().copied()) {
        match decoded {
            Ok(ch) => {
                if upper {
                    for mapped in ch.to_uppercase() {
                        output_units += mapped.len_utf16() as u64;
                        output_bytes += mapped.len_utf8();
                    }
                } else {
                    for mapped in ch.to_lowercase() {
                        output_units += mapped.len_utf16() as u64;
                        output_bytes += mapped.len_utf8();
                    }
                }
            }
            Err(_) => {
                output_units += 1;
            }
        }
    }
    let size = vm.reserve_units(output_units)?;
    vm.admit_scratch::<u8>(output_bytes)?;
    let mut out = Interp::reserved_vec(size)?;
    let mut scalar_run = admitted_scalar_run(vm, units.len())?;
    let flush = |scalar_run: &mut String, out: &mut Vec<u16>| {
        if upper {
            out.extend(scalar_run.to_uppercase().encode_utf16());
        } else {
            out.extend(scalar_run.to_lowercase().encode_utf16());
        }
        scalar_run.clear();
    };
    for decoded in char::decode_utf16(units.iter().copied()) {
        match decoded {
            Ok(ch) => scalar_run.push(ch),
            Err(error) => {
                flush(&mut scalar_run, &mut out);
                out.push(error.unpaired_surrogate());
            }
        }
    }
    flush(&mut scalar_run, &mut out);
    debug_assert_eq!(out.len(), size);
    Ok(out)
}

/// At most three UTF-8 bytes per UTF-16 code unit (four bytes for a pair).
fn admitted_scalar_run(vm: &mut Interp, units: usize) -> Result<String, Step> {
    let bytes = units
        .checked_mul(3)
        .ok_or(Step::Host(Halt::HeapExhausted))?;
    vm.admit_scratch::<u8>(bytes)?;
    let mut run = String::new();
    run.try_reserve_exact(bytes)
        .map_err(|_| Step::Host(Halt::HostAllocationFailed))?;
    Ok(run)
}

/// Apply the locale tailoring of Unicode `SpecialCasing.txt` before the
/// Unicode whole-string conversion. Turkish and Azeri specialize dotted and
/// dotless I; Lithuanian keeps the dot of i and j under further accents
/// above. Every other supported or fallback locale uses default casing. The
/// language is the first subtag only.
///
/// The conditions (`Before_Dot`, `After_I`, `More_Above`,
/// `After_Soft_Dotted`) look across intervening combining marks: a scan
/// passes any mark whose canonical combining class is neither 0 nor 230 and
/// stops at the first character that is. A lone surrogate stops a scan.
pub(super) fn unicode_locale_case_convert_utf16(
    vm: &mut Interp,
    units: &[u16],
    upper: bool,
    locale: &str,
) -> Result<Vec<u16>, Step> {
    let language = locale.split('-').next().unwrap_or(locale);
    let lithuanian = match language {
        "tr" | "az" => false,
        "lt" => true,
        _ => return unicode_case_convert_utf16(vm, units, upper),
    };
    // A Lithuanian lowercase mapping turns one unit into up to three
    // (`Ì` becomes `i`, U+0307, U+0300); the Turkic ones never grow.
    let expansion = if lithuanian { 3 } else { 1 };
    let mut tailored = vm.reserve_scratch(
        units
            .len()
            .checked_mul(expansion)
            .ok_or(Step::Host(Halt::HeapExhausted))?,
    )?;
    let mut index = 0;
    while index < units.len() {
        let (code_point, length) = code_point_at(units, index);
        let after = index + length;
        if lithuanian {
            if upper {
                // Remove DOT ABOVE after a soft-dotted letter.
                if !(code_point == 0x0307 && after_soft_dotted(units, index)) {
                    tailored.extend_from_slice(&units[index..after]);
                }
            } else {
                match code_point {
                    0x0049 | 0x004A | 0x012E if more_above(units, after) => {
                        tailored.push(match code_point {
                            0x0049 => 0x0069,
                            0x004A => 0x006A,
                            _ => 0x012F,
                        });
                        tailored.push(0x0307);
                    }
                    0x00CC => tailored.extend_from_slice(&[0x0069, 0x0307, 0x0300]),
                    0x00CD => tailored.extend_from_slice(&[0x0069, 0x0307, 0x0301]),
                    0x0128 => tailored.extend_from_slice(&[0x0069, 0x0307, 0x0303]),
                    _ => tailored.extend_from_slice(&units[index..after]),
                }
            }
        } else if upper {
            tailored.push(match code_point {
                0x0069 => 0x0130,
                0x0131 => 0x0049,
                _ => units[index],
            });
            if length == 2 {
                tailored.push(units[index + 1]);
            }
        } else {
            match code_point {
                0x0130 => tailored.push(0x0069),
                // Default lowercasing maps the I before a dot to i.
                0x0049 if !before_dot(units, after) => tailored.push(0x0131),
                // Remove DOT ABOVE after I.
                0x0307 if after_i(units, index) => {}
                _ => tailored.extend_from_slice(&units[index..after]),
            }
        }
        index = after;
    }
    unicode_case_convert_utf16(vm, &tailored, upper)
}

/// The code point that starts at `index` and its length in code units. A lone
/// surrogate is its own code point.
fn code_point_at(units: &[u16], index: usize) -> (u32, usize) {
    let unit = units[index];
    if (0xD800..0xDC00).contains(&unit) {
        if let Some(&trail) = units.get(index + 1) {
            if (0xDC00..0xE000).contains(&trail) {
                let code_point =
                    0x10000 + ((u32::from(unit) - 0xD800) << 10) + (u32::from(trail) - 0xDC00);
                return (code_point, 2);
            }
        }
    }
    (u32::from(unit), 1)
}

/// The code point that ends just before `end` and its length in code units.
fn code_point_before(units: &[u16], end: usize) -> (u32, usize) {
    let unit = units[end - 1];
    if (0xDC00..0xE000).contains(&unit) && end >= 2 {
        let lead = units[end - 2];
        if (0xD800..0xDC00).contains(&lead) {
            return code_point_at(units, end - 2);
        }
    }
    (u32::from(unit), 1)
}

/// The canonical combining class of a code point; 0 for a lone surrogate.
fn combining_class(code_point: u32) -> u8 {
    if (0xD800..0xE000).contains(&code_point) {
        return 0;
    }
    icu_normalizer::properties::CanonicalCombiningClassMap::new().get32_u8(code_point)
}

/// The first code point at or after `start` whose combining class is 0 or
/// 230 (Above), with that class; `None` when the string ends first.
fn next_stop(units: &[u16], start: usize) -> Option<(u32, u8)> {
    let mut index = start;
    while index < units.len() {
        let (code_point, length) = code_point_at(units, index);
        let class = combining_class(code_point);
        if class == 0 || class == 230 {
            return Some((code_point, class));
        }
        index += length;
    }
    None
}

/// The last code point before `end` whose combining class is 0 or 230;
/// `None` when the string starts first.
fn previous_stop(units: &[u16], end: usize) -> Option<u32> {
    let mut index = end;
    while index > 0 {
        let (code_point, length) = code_point_before(units, index);
        let class = combining_class(code_point);
        if class == 0 || class == 230 {
            return Some(code_point);
        }
        index -= length;
    }
    None
}

/// `Before_Dot`: U+0307 follows, with no class 0 or 230 character between.
fn before_dot(units: &[u16], after: usize) -> bool {
    next_stop(units, after).is_some_and(|(code_point, _)| code_point == 0x0307)
}

/// `More_Above`: a class 230 character follows, with no class 0 or 230
/// character between.
fn more_above(units: &[u16], after: usize) -> bool {
    next_stop(units, after).is_some_and(|(_, class)| class == 230)
}

/// `After_I`: the last preceding base character is I, with no class 0 or
/// 230 character between.
fn after_i(units: &[u16], index: usize) -> bool {
    previous_stop(units, index) == Some(0x0049)
}

/// `After_Soft_Dotted`: a soft-dotted character precedes, with no class 0 or
/// 230 character between.
fn after_soft_dotted(units: &[u16], index: usize) -> bool {
    previous_stop(units, index).is_some_and(is_soft_dotted)
}

/// The `Soft_Dotted` property, from Unicode 16.0.0 `PropList.txt` (the
/// version of Rust's own case tables; the list is the same in 17.0.0).
const SOFT_DOTTED: &[(u32, u32)] = &[
    (0x0069, 0x006A),
    (0x012F, 0x012F),
    (0x0249, 0x0249),
    (0x0268, 0x0268),
    (0x029D, 0x029D),
    (0x02B2, 0x02B2),
    (0x03F3, 0x03F3),
    (0x0456, 0x0456),
    (0x0458, 0x0458),
    (0x1D62, 0x1D62),
    (0x1D96, 0x1D96),
    (0x1DA4, 0x1DA4),
    (0x1DA8, 0x1DA8),
    (0x1E2D, 0x1E2D),
    (0x1ECB, 0x1ECB),
    (0x2071, 0x2071),
    (0x2148, 0x2149),
    (0x2C7C, 0x2C7C),
    (0x1D422, 0x1D423),
    (0x1D456, 0x1D457),
    (0x1D48A, 0x1D48B),
    (0x1D4BE, 0x1D4BF),
    (0x1D4F2, 0x1D4F3),
    (0x1D526, 0x1D527),
    (0x1D55A, 0x1D55B),
    (0x1D58E, 0x1D58F),
    (0x1D5C2, 0x1D5C3),
    (0x1D5F6, 0x1D5F7),
    (0x1D62A, 0x1D62B),
    (0x1D65E, 0x1D65F),
    (0x1D692, 0x1D693),
    (0x1DF1A, 0x1DF1A),
    (0x1E04C, 0x1E04D),
    (0x1E068, 0x1E068),
];

fn is_soft_dotted(code_point: u32) -> bool {
    SOFT_DOTTED
        .iter()
        .any(|&(first, last)| (first..=last).contains(&code_point))
}

#[derive(Clone, Copy)]
pub(super) enum UnicodeNormalizationForm {
    Nfc,
    Nfd,
    Nfkc,
    Nfkd,
}

/// Normalize a JavaScript UTF-16 string without replacing lone surrogates.
/// ICU4X's UTF-16 entry point deliberately maps invalid pairs to U+FFFD, so
/// valid scalar runs are normalized separately and each unpaired surrogate is
/// copied verbatim as a normalization boundary.
pub(super) fn unicode_normalize_utf16(
    vm: &mut Interp,
    units: &[u16],
    form: UnicodeNormalizationForm,
) -> Result<Vec<u16>, Step> {
    let mut out = Vec::new();
    let mut scalar_run = admitted_scalar_run(vm, units.len())?;
    // ICU's canonical-ordering buffer retains (scalar, combining class) pairs.
    // The pinned ICU data's largest compatibility decomposition is 18
    // scalars (U+FDFA); include its complete expansion in scratch admission.
    vm.admit_scratch::<(char, u8)>(
        units
            .len()
            .checked_mul(18)
            .ok_or(Step::Host(Halt::HeapExhausted))?,
    )?;
    let flush =
        |vm: &mut Interp, scalar_run: &mut String, out: &mut Vec<u16>| -> Result<(), Step> {
            let mut append = |ch: char| -> Result<(), Step> {
                let mut units = [0u16; 2];
                vm.extend_reserved_units(out, ch.encode_utf16(&mut units))
            };
            match form {
                UnicodeNormalizationForm::Nfc => {
                    for ch in icu_normalizer::ComposingNormalizer::new_nfc()
                        .normalize_iter(scalar_run.chars())
                    {
                        append(ch)?;
                    }
                }
                UnicodeNormalizationForm::Nfd => {
                    for ch in icu_normalizer::DecomposingNormalizer::new_nfd()
                        .normalize_iter(scalar_run.chars())
                    {
                        append(ch)?;
                    }
                }
                UnicodeNormalizationForm::Nfkc => {
                    for ch in icu_normalizer::ComposingNormalizer::new_nfkc()
                        .normalize_iter(scalar_run.chars())
                    {
                        append(ch)?;
                    }
                }
                UnicodeNormalizationForm::Nfkd => {
                    for ch in icu_normalizer::DecomposingNormalizer::new_nfkd()
                        .normalize_iter(scalar_run.chars())
                    {
                        append(ch)?;
                    }
                }
            }
            scalar_run.clear();
            Ok(())
        };
    for decoded in char::decode_utf16(units.iter().copied()) {
        match decoded {
            Ok(ch) => scalar_run.push(ch),
            Err(error) => {
                flush(vm, &mut scalar_run, &mut out)?;
                vm.extend_reserved_units(&mut out, &[error.unpaired_surrogate()])?;
            }
        }
    }
    flush(vm, &mut scalar_run, &mut out)?;
    Ok(out)
}

/// The stored UTF-16BE payload for a Rust `&str`, encoding it to code units
/// (`str::encode_utf16`) then to big-endian bytes.
pub(super) fn str_to_be16(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len() * 2);
    for u in s.encode_utf16() {
        out.extend_from_slice(&u.to_be_bytes());
    }
    out
}

/// Decode the XS compiler's CESU-8 string-literal operand (as it sits in the
/// bytecode, including its trailing NUL) into UTF-16 code units. CESU-8 encodes
/// each UTF-16 code unit as its own 1–3 byte UTF-8-shaped sequence — a BMP
/// scalar directly, a surrogate half (`0xED 0xA0..BF ..`) as one unit — so the
/// decode is one unit per sequence, preserving lone surrogates. A stray 4-byte
/// UTF-8 astral sequence (should not appear in CESU-8) is split into its
/// surrogate pair. A trailing NUL and any malformed tail are dropped.
pub(super) fn cesu8_to_units(bytes: &[u8]) -> Vec<u16> {
    let mut units = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let b0 = bytes[i];
        if b0 == 0 {
            break; // the compiler's trailing NUL terminator
        } else if b0 < 0x80 {
            units.push(b0 as u16);
            i += 1;
        } else if b0 < 0xE0 {
            if i + 1 >= bytes.len() {
                break;
            }
            let cp = (((b0 & 0x1F) as u32) << 6) | (bytes[i + 1] & 0x3F) as u32;
            units.push(cp as u16);
            i += 2;
        } else if b0 < 0xF0 {
            if i + 2 >= bytes.len() {
                break;
            }
            let cp = (((b0 & 0x0F) as u32) << 12)
                | (((bytes[i + 1] & 0x3F) as u32) << 6)
                | (bytes[i + 2] & 0x3F) as u32;
            units.push(cp as u16); // BMP scalar or a lone surrogate half
            i += 3;
        } else {
            if i + 3 >= bytes.len() {
                break;
            }
            let cp = (((b0 & 0x07) as u32) << 18)
                | (((bytes[i + 1] & 0x3F) as u32) << 12)
                | (((bytes[i + 2] & 0x3F) as u32) << 6)
                | (bytes[i + 3] & 0x3F) as u32;
            // Only a value in the astral range has a surrogate pair. Two
            // shapes reach here without one, neither of which the compiler
            // emits: an OVERLONG sequence (`F0 80 80 80` is zero, and
            // `cp - 0x10000` would wrap), and a lead byte above `F4` —
            // including `F8..FF`, which is not a UTF-8 lead at all and whose
            // low three bits this mask silently accepts — carrying `cp` past
            // `0x10FFFF`. Both are a malformed tail, which this decoder drops
            // exactly as it drops a truncated one above.
            if !(0x10000..=0x10FFFF).contains(&cp) {
                break;
            }
            // A genuine astral scalar → its surrogate pair (two code units).
            let v = cp - 0x10000;
            units.push((0xD800 + (v >> 10)) as u16);
            units.push((0xDC00 + (v & 0x3FF)) as u16);
            i += 4;
        }
    }
    units
}

/// Whether a Unicode scalar/code unit belongs to ECMAScript's exact
/// WhiteSpace or LineTerminator set. In particular U+FEFF is included and
/// U+0085 (which Rust's Unicode `trim` accepts) is not.
pub(super) fn is_ecma_whitespace(c: u32) -> bool {
    matches!(
        c,
        0x0009..=0x000D
            | 0x0020
            | 0x00A0
            | 0x1680
            | 0x2000..=0x200A
            | 0x2028
            | 0x2029
            | 0x202F
            | 0x205F
            | 0x3000
            | 0xFEFF
    )
}

pub(super) fn trim_ecma_whitespace(source: &str) -> &str {
    source.trim_matches(|c: char| is_ecma_whitespace(c as u32))
}

#[cfg(test)]
mod cesu8_decoder {
    use super::cesu8_to_units;

    /// The decoder's contract on the 4-byte branch, which is the one shape
    /// the XS compiler never emits and a crafted bytecode operand can.
    ///
    /// Found by the `bytecode_decoder` fuzz target: `F0 80 80 80` decodes to
    /// zero, and the surrogate-pair arithmetic subtracted `0x10000` from it,
    /// which panics under this workspace's `overflow-checks = true` release
    /// profile — an engine abort reachable from bytes, which is precisely
    /// what the tripwire lane exists to catch.
    #[test]
    fn a_malformed_four_byte_sequence_is_dropped_not_wrapped() {
        // Overlong: the lead promises four bytes for a value of zero.
        assert_eq!(cesu8_to_units(&[0xF0, 0x80, 0x80, 0x80]), Vec::<u16>::new());
        // Past the Unicode range: `F7 BF BF BF` is 0x1FFFFF.
        assert_eq!(cesu8_to_units(&[0xF7, 0xBF, 0xBF, 0xBF]), Vec::<u16>::new());
        // Not a UTF-8 lead byte at all; the `& 0x07` mask accepts its low
        // bits, so only the range check refuses it.
        assert_eq!(cesu8_to_units(&[0xFF, 0xBF, 0xBF, 0xBF]), Vec::<u16>::new());
        // A malformed tail drops only the tail, exactly as a truncated one
        // does: what precedes it still decodes.
        assert_eq!(
            cesu8_to_units(&[b'a', b'b', 0xF0, 0x80, 0x80, 0x80]),
            vec![0x61, 0x62]
        );
    }

    /// The branch still does its job: a genuine astral scalar becomes its
    /// surrogate pair, at both ends of the range.
    #[test]
    fn a_genuine_astral_scalar_still_becomes_its_surrogate_pair() {
        // U+10000, the first astral scalar.
        assert_eq!(
            cesu8_to_units(&[0xF0, 0x90, 0x80, 0x80]),
            vec![0xD800, 0xDC00]
        );
        // U+10FFFF, the last one.
        assert_eq!(
            cesu8_to_units(&[0xF4, 0x8F, 0xBF, 0xBF]),
            vec![0xDBFF, 0xDFFF]
        );
        // U+1F600, and a CESU-8 surrogate half beside it to show the two
        // encodings coexist in one operand.
        assert_eq!(
            cesu8_to_units(&[0xF0, 0x9F, 0x98, 0x80, 0xED, 0xA0, 0x80]),
            vec![0xD83D, 0xDE00, 0xD800]
        );
    }
}

#[cfg(test)]
mod locale_casing {
    use super::{unicode_case_convert_utf16, unicode_locale_case_convert_utf16};
    use crate::interp::Interp;

    fn convert(units: &[u16], upper: bool, locale: &str) -> Vec<u16> {
        let mut vm = Interp::new();
        match unicode_locale_case_convert_utf16(&mut vm, units, upper, locale) {
            Ok(converted) => converted,
            Err(_) => panic!("locale case conversion of {units:04X?} halted"),
        }
    }

    fn lower(units: &[u16], locale: &str) -> Vec<u16> {
        convert(units, false, locale)
    }

    fn upper(units: &[u16], locale: &str) -> Vec<u16> {
        convert(units, true, locale)
    }

    /// `Before_Dot` and `After_I` pass a mark of class 220 (DOT BELOW): the
    /// I keeps its dot, which is the U+0307 after the mark, removed.
    #[test]
    fn turkish_i_before_a_dot_past_a_class_220_mark_is_dotted() {
        assert_eq!(lower(&[0x0049, 0x0323, 0x0307], "tr"), [0x0069, 0x0323]);
        assert_eq!(lower(&[0x0049, 0x0323, 0x0307], "az"), [0x0069, 0x0323]);
    }

    /// A class 230 mark ends the scan: the dot is not the I's.
    #[test]
    fn turkish_i_before_a_class_230_mark_is_dotless() {
        assert_eq!(
            lower(&[0x0049, 0x0300, 0x0307], "tr"),
            [0x0131, 0x0300, 0x0307]
        );
    }

    #[test]
    fn turkish_dotted_capital_i_lowercases_to_i() {
        assert_eq!(lower(&[0x0049, 0x0307], "tr"), [0x0069]);
        assert_eq!(lower(&[0x0130], "tr"), [0x0069]);
        assert_eq!(lower(&[0x0049], "tr-TR"), [0x0131]);
    }

    #[test]
    fn azeri_i_uppercases_to_dotted_capital_i() {
        assert_eq!(upper(&[0x0069], "az"), [0x0130]);
        assert_eq!(upper(&[0x0131], "az"), [0x0049]);
    }

    /// `More_Above` for I, J and I WITH OGONEK; the accented capitals always
    /// gain the dot.
    #[test]
    fn lithuanian_i_and_j_keep_their_dot_under_more_accents_above() {
        assert_eq!(lower(&[0x0049, 0x0300], "lt"), [0x0069, 0x0307, 0x0300]);
        assert_eq!(lower(&[0x004A, 0x0300], "lt"), [0x006A, 0x0307, 0x0300]);
        assert_eq!(lower(&[0x012E, 0x0300], "lt"), [0x012F, 0x0307, 0x0300]);
        assert_eq!(
            lower(&[0x0049, 0x0325, 0x0300], "lt"),
            [0x0069, 0x0307, 0x0325, 0x0300]
        );
        // An astral class 230 mark (MUSICAL SYMBOL COMBINING DOIT).
        assert_eq!(
            lower(&[0x004A, 0xD834, 0xDD85], "lt-LT"),
            [0x006A, 0x0307, 0xD834, 0xDD85]
        );
        assert_eq!(lower(&[0x00CC], "lt"), [0x0069, 0x0307, 0x0300]);
        assert_eq!(lower(&[0x00CD], "lt"), [0x0069, 0x0307, 0x0301]);
        assert_eq!(lower(&[0x0128], "lt"), [0x0069, 0x0307, 0x0303]);
    }

    /// Without a mark above, or past a class 0 character, I and J lowercase
    /// by default.
    #[test]
    fn lithuanian_i_without_more_above_lowercases_by_default() {
        assert_eq!(lower(&[0x0049, 0x0325], "lt"), [0x0069, 0x0325]);
        assert_eq!(
            lower(&[0x004A, 0x0041, 0x0300], "lt"),
            [0x006A, 0x0061, 0x0300]
        );
        // A lone surrogate ends the scan.
        assert_eq!(
            lower(&[0x0049, 0xD834, 0x0300], "lt"),
            [0x0069, 0xD834, 0x0300]
        );
    }

    /// `After_Soft_Dotted`, directly and past a class 220 mark.
    #[test]
    fn lithuanian_uppercase_drops_the_dot_after_a_soft_dotted_letter() {
        assert_eq!(upper(&[0x0069, 0x0307], "lt"), [0x0049]);
        assert_eq!(upper(&[0x0069, 0x0323, 0x0307], "lt"), [0x0049, 0x0323]);
        assert_eq!(upper(&[0x012F, 0x0307], "lt"), [0x012E]);
        // MATHEMATICAL BOLD SMALL I has no uppercase.
        assert_eq!(upper(&[0xD835, 0xDC22, 0x0307], "lt"), [0xD835, 0xDC22]);
        // A capital I is not soft-dotted, and a class 230 mark ends the scan.
        assert_eq!(upper(&[0x0049, 0x0307], "lt"), [0x0049, 0x0307]);
        assert_eq!(
            upper(&[0x0069, 0x0300, 0x0307], "lt"),
            [0x0049, 0x0300, 0x0307]
        );
    }

    /// Lithuanian does not inherit the Turkic rules, nor they its.
    #[test]
    fn the_tailorings_do_not_cross_languages() {
        assert_eq!(upper(&[0x0069], "lt"), [0x0049]);
        assert_eq!(lower(&[0x0049], "lt"), [0x0069]);
        assert_eq!(lower(&[0x0049, 0x0300], "tr"), [0x0131, 0x0300]);
        assert_eq!(upper(&[0x0069, 0x0307], "tr"), [0x0130, 0x0307]);
    }

    /// Every other locale uses default casing, where İ lowercases to i and
    /// U+0307.
    #[test]
    fn other_locales_use_default_casing() {
        assert_eq!(lower(&[0x0130], "en"), [0x0069, 0x0307]);
        assert_eq!(lower(&[0x00CC], "en"), [0x00EC]);
        assert_eq!(upper(&[0x0069, 0x0307], "en"), [0x0049, 0x0307]);
        let mut vm = Interp::new();
        let default = match unicode_case_convert_utf16(&mut vm, &[0x0130], false) {
            Ok(converted) => converted,
            Err(_) => panic!("default case conversion halted"),
        };
        assert_eq!(default, [0x0069, 0x0307]);
    }
}
