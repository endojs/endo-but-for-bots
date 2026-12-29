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

/// Apply the conditional, language-sensitive mappings of Unicode
/// `SpecialCasing.txt` before the Unicode whole-string conversion (ECMA-402
/// TransformCase). Turkish and Azeri specialize dotted and dotless I, with
/// the `After_I` and `Not_Before_Dot` contexts; Lithuanian keeps the dot of
/// a lowercased I, J or I with ogonek before an accent above (`More_Above`)
/// and drops a combining dot above a soft-dotted letter when uppercasing
/// (`After_Soft_Dotted`). Every other locale uses default casing.
pub(super) fn unicode_locale_case_convert_utf16(
    vm: &mut Interp,
    units: &[u16],
    upper: bool,
    locale: &str,
) -> Result<Vec<u16>, Step> {
    let language = locale.split('-').next().unwrap_or(locale);
    let turkic = matches!(language, "tr" | "az");
    if !turkic && language != "lt" {
        return unicode_case_convert_utf16(vm, units, upper);
    }
    // A Lithuanian precomposed I with an accent lowercases to three units.
    let capacity = units
        .len()
        .checked_mul(3)
        .ok_or(Step::Host(Halt::HeapExhausted))?;
    let mut points = vm.reserve_scratch::<u32>(units.len())?;
    points.extend(code_points_utf16(units));
    let mut tailored = vm.reserve_scratch(capacity)?;
    for (index, &point) in points.iter().enumerate() {
        let mapped: &[u16] = match (turkic, upper, point) {
            (true, true, 0x0069) => &[0x0130],
            (true, false, 0x0130) => &[0x0069],
            (true, false, 0x0307) if casing_context_before(&points[..index], |p| p == 0x0049) => {
                &[]
            }
            (true, false, 0x0049)
                if !casing_context_after(&points[index + 1..], |p| p == 0x0307) =>
            {
                &[0x0131]
            }
            (false, false, 0x0049 | 0x004A | 0x012E)
                if casing_context_after(&points[index + 1..], |p| combining_class(p) == 230) =>
            {
                match point {
                    0x0049 => &[0x0069, 0x0307],
                    0x004A => &[0x006A, 0x0307],
                    _ => &[0x012F, 0x0307],
                }
            }
            (false, false, 0x00CC) => &[0x0069, 0x0307, 0x0300],
            (false, false, 0x00CD) => &[0x0069, 0x0307, 0x0301],
            (false, false, 0x0128) => &[0x0069, 0x0307, 0x0303],
            (false, true, 0x0307)
                if casing_context_before(&points[..index], ironhorse_regexp::is_soft_dotted) =>
            {
                &[]
            }
            _ => {
                let mut buffer = [0u16; 2];
                let encoded = encode_code_point_utf16(point, &mut buffer);
                tailored.extend_from_slice(encoded);
                continue;
            }
        };
        tailored.extend_from_slice(mapped);
    }
    unicode_case_convert_utf16(vm, &tailored, upper)
}

/// The code points of a UTF-16 sequence, each unpaired surrogate kept as its
/// own code unit value.
fn code_points_utf16(units: &[u16]) -> impl Iterator<Item = u32> + '_ {
    char::decode_utf16(units.iter().copied()).map(|decoded| match decoded {
        Ok(ch) => u32::from(ch),
        Err(error) => u32::from(error.unpaired_surrogate()),
    })
}

fn encode_code_point_utf16(point: u32, buffer: &mut [u16; 2]) -> &[u16] {
    match char::from_u32(point) {
        Some(ch) => ch.encode_utf16(buffer),
        None => {
            // An unpaired surrogate, which fits one code unit.
            buffer[0] = point as u16;
            &buffer[..1]
        }
    }
}

fn combining_class(point: u32) -> u8 {
    icu_normalizer::properties::CanonicalCombiningClassMapBorrowed::new().get32_u8(point)
}

/// A casing context that looks back (Unicode 3.13, table 3-17): the nearest
/// earlier code point that `matches`, with no intervening code point of
/// combining class 0 or 230 (Above).
fn casing_context_before(before: &[u32], matches: impl Fn(u32) -> bool) -> bool {
    for &point in before.iter().rev() {
        if matches(point) {
            return true;
        }
        if matches!(combining_class(point), 0 | 230) {
            return false;
        }
    }
    false
}

/// A casing context that looks ahead: the nearest later code point that
/// `matches`, with no intervening code point of combining class 0 or 230.
fn casing_context_after(after: &[u32], matches: impl Fn(u32) -> bool) -> bool {
    for &point in after {
        if matches(point) {
            return true;
        }
        if matches!(combining_class(point), 0 | 230) {
            return false;
        }
    }
    false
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
