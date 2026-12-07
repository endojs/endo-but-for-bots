//! `DEFAULT_KEYS` against the `c/moddable` pin it was copied from.
//!
//! The meter's `DEFAULT_KEYS` is a copy of XS's `gxIDStrings`
//! (`xs/sources/xsCommon.c`) without its leading `"@"` (`XS_NO_ID`) entry.
//! Membership decides whether a runtime property name is already interned
//! (no `fxNewSlot` charge) or novel (one charge), and every key is hashed
//! into the frozen cost-table digest, so a drift between the copy and the
//! pin is a metering difference that no other test sees.
//!
//! `gxIDStrings` is not one table: parts of it sit under `#if mx...` feature
//! flags, and `XS_ID_COUNT` in `xsCommon.h` follows the same flags. This test
//! evaluates them the way the XS oracle is built: the defaults in
//! `xsCommon.h`, overridden by the `.define("mx...", ...)` calls in
//! `xs-oracle/build.rs`. It then compares that table to `DEFAULT_KEYS`
//! entry by entry, so a failure names the index and both strings.
//!
//! At the pin, the oracle builds with `mxImmutableArrayBuffers` 0 (the
//! `xsCommon.h` default), so its XS interns none of the three Immutable
//! ArrayBuffer names. `DEFAULT_KEYS` carries two of them. Neither feature
//! setting reproduces the copy: with the flag on, XS also interns
//! `sliceToImmutable`, which `DEFAULT_KEYS` lacks. Both departures are
//! listed below and asserted to be exactly the differences, so the test
//! fails if any other key drifts, and fails if the table is corrected
//! without updating them: a meter release that settles on one build
//! empties that build's list and lists the other build's differences.
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use ironhorse_vm::default_keys::DEFAULT_KEYS;

/// Keys in `DEFAULT_KEYS` that the oracle's XS does not intern at boot: the
/// `#if mxImmutableArrayBuffers` names, a feature the oracle build leaves
/// off and the engine does not implement. A runtime key with one of these
/// names meters one `fxNewSlot` on XS and nothing on Ironhorse. Removing
/// them changes `ironhorse_meter::digest`, so it waits for a meter release
/// with its own `releases.rs` pin and `COST_TABLE_VERSION` bump.
const KNOWN_EXTRA: &[&str] = &["immutable", "transferToImmutable"];

/// Keys an XS built with `mxImmutableArrayBuffers` on interns that
/// `DEFAULT_KEYS` lacks. Recorded so that a meter release which decides to
/// model that build instead knows the one key it must add.
const MISSING_IF_IMMUTABLE: &[&str] = &["sliceToImmutable"];

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn xs_source(name: &str) -> String {
    let path = manifest_dir()
        .join("../../../c/moddable/xs/sources")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The body of the first `{ ... }` block after `opening`, as lines.
fn block<'a>(source: &'a str, opening: &str) -> Vec<&'a str> {
    let start = source
        .find(opening)
        .unwrap_or_else(|| panic!("{opening:?} not found"));
    let body = &source[start + opening.len()..];
    let end = body.find("\n};").expect("block end");
    body[..end]
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect()
}

/// The `mx...` feature flags the oracle builds XS with: each
/// `#ifndef mxX / #define mxX V / #endif` default in `xsCommon.h`, then each
/// `.define("mxX", Some("V"))` in `xs-oracle/build.rs` over it.
fn oracle_flags() -> BTreeMap<String, bool> {
    let mut flags = BTreeMap::new();
    let header = xs_source("xsCommon.h");
    let lines: Vec<&str> = header.lines().map(str::trim).collect();
    for window in lines.windows(3) {
        if let [ifndef, define, "#endif"] = window {
            let Some(name) = ifndef.strip_prefix("#ifndef mx") else {
                continue;
            };
            let name = format!("mx{name}");
            let words: Vec<&str> = define.split_whitespace().collect();
            if let ["#define", defined, value] = words[..] {
                if defined == name {
                    flags.insert(name, value != "0");
                }
            }
        }
    }
    let build = std::fs::read_to_string(manifest_dir().join("../xs-oracle/build.rs"))
        .expect("xs-oracle/build.rs");
    for line in build.lines() {
        let Some(rest) = line.trim().strip_prefix(".define(\"mx") else {
            continue;
        };
        let (name, value) = rest.split_once("\", ").expect("define arguments");
        let value = value.strip_suffix(')').expect("define closes");
        let on = match value {
            "None" => true,
            _ => {
                let quoted = value
                    .strip_prefix("Some(\"")
                    .and_then(|v| v.strip_suffix("\")"))
                    .unwrap_or_else(|| panic!("unexpected define value {value:?}"));
                quoted != "0"
            }
        };
        flags.insert(format!("mx{name}"), on);
    }
    flags
}

/// The lines of a block that the flags enable. Only one level of
/// `#if NAME ... #endif` is understood; any other directive, or a flag with
/// no known value, fails loudly rather than comparing a guess.
fn enabled<'a>(lines: &[&'a str], flags: &BTreeMap<String, bool>) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut condition: Option<bool> = None;
    for &line in lines {
        if let Some(name) = line.strip_prefix("#if ") {
            assert!(condition.is_none(), "nested #if at {line:?}");
            let name = name.trim();
            let on = *flags
                .get(name)
                .unwrap_or_else(|| panic!("no value for feature flag {name}"));
            condition = Some(on);
        } else if line == "#endif" {
            assert!(condition.take().is_some(), "#endif without #if");
        } else if line.starts_with('#') {
            panic!("unsupported directive {line:?}");
        } else if condition != Some(false) {
            out.push(line);
        }
    }
    assert!(condition.is_none(), "unterminated #if");
    out
}

/// A `"..."` C string literal with an optional trailing comma, decoded.
fn c_string(line: &str) -> String {
    let literal = line.strip_suffix(',').unwrap_or(line);
    let inner = literal
        .strip_prefix('"')
        .and_then(|l| l.strip_suffix('"'))
        .unwrap_or_else(|| panic!("not a string literal: {line:?}"));
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some(e @ ('\\' | '"')) => out.push(e),
                other => panic!("unsupported escape \\{other:?} in {line:?}"),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// `gxIDStrings` as XS builds it under `flags`, without the `"@"` entry,
/// after checking its length against `XS_ID_COUNT` under the same flags.
fn xs_default_keys(flags: &BTreeMap<String, bool>) -> Vec<String> {
    let common = xs_source("xsCommon.c");
    let strings: Vec<String> = enabled(&block(&common, "gxIDStrings[XS_ID_COUNT] = {"), flags)
        .into_iter()
        .map(c_string)
        .collect();

    let header = xs_source("xsCommon.h");
    let ids = enabled(&block(&header, "enum {\n\tXS_NO_ID = 0,"), flags);
    let count_at = ids
        .iter()
        .position(|&l| l == "XS_ID_COUNT")
        .expect("XS_ID_COUNT in the id enum");
    for id in &ids[..count_at] {
        assert!(
            id.starts_with('_') && id.ends_with(','),
            "unexpected id enum entry {id:?}"
        );
    }
    // `XS_NO_ID` opened the block, so the entries before `XS_ID_COUNT`
    // number one less than its value.
    let id_count = count_at + 1;
    assert_eq!(
        strings.len(),
        id_count,
        "gxIDStrings has {} entries but XS_ID_COUNT is {id_count}",
        strings.len()
    );
    assert_eq!(strings[0], "@", "the XS_NO_ID placeholder");
    strings[1..].to_vec()
}

/// Compare `table` to `pin` after taking `extra` out of the table and
/// `missing` out of the pin: each listed key must be a real difference, and
/// what remains must agree index by index.
fn assert_matches_except(pin: &[String], table: &[&str], extra: &[&str], missing: &[&str]) {
    let pin_set: BTreeSet<&str> = pin.iter().map(String::as_str).collect();
    let table_set: BTreeSet<&str> = table.iter().copied().collect();
    for key in extra {
        assert!(
            table_set.contains(key) && !pin_set.contains(key),
            "{key:?} is listed as a departure but is no longer one; empty it from the list"
        );
    }
    for key in missing {
        assert!(
            pin_set.contains(key) && !table_set.contains(key),
            "{key:?} is listed as missing but is no longer; empty it from the list"
        );
    }
    let table: Vec<(usize, &str)> = table
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, k)| !extra.contains(k))
        .collect();
    let pin: Vec<&str> = pin
        .iter()
        .map(String::as_str)
        .filter(|k| !missing.contains(k))
        .collect();
    for (i, (&(table_index, ours), theirs)) in table.iter().zip(&pin).enumerate() {
        assert_eq!(
            ours, *theirs,
            "DEFAULT_KEYS[{table_index}] is {ours:?} where XS has {theirs:?} (comparison index {i})"
        );
    }
    assert_eq!(
        table.len(),
        pin.len(),
        "DEFAULT_KEYS and XS agree on a common prefix but differ in length: next ours {:?}, next XS {:?}",
        table.get(pin.len()).map(|(_, k)| k),
        pin.get(table.len())
    );
}

#[test]
fn default_keys_has_no_duplicates() {
    let mut seen = BTreeSet::new();
    for (i, key) in DEFAULT_KEYS.iter().enumerate() {
        assert!(seen.insert(*key), "DEFAULT_KEYS[{i}] repeats {key:?}");
    }
}

#[test]
fn default_keys_match_the_oracle_build_of_xs() {
    let flags = oracle_flags();
    let pin = xs_default_keys(&flags);
    println!(
        "XS as the oracle builds it interns {} default keys; DEFAULT_KEYS has {}; \
         known extra in DEFAULT_KEYS: {KNOWN_EXTRA:?}",
        pin.len(),
        DEFAULT_KEYS.len()
    );
    assert_matches_except(&pin, DEFAULT_KEYS, KNOWN_EXTRA, &[]);
}

#[test]
fn default_keys_match_xs_with_immutable_array_buffers() {
    let mut flags = oracle_flags();
    assert_eq!(
        flags.insert("mxImmutableArrayBuffers".into(), true),
        Some(false),
        "the oracle no longer builds with mxImmutableArrayBuffers off; revisit KNOWN_EXTRA"
    );
    let pin = xs_default_keys(&flags);
    println!(
        "XS with mxImmutableArrayBuffers interns {} default keys; DEFAULT_KEYS has {}; \
         missing from DEFAULT_KEYS: {MISSING_IF_IMMUTABLE:?}",
        pin.len(),
        DEFAULT_KEYS.len()
    );
    assert_matches_except(&pin, DEFAULT_KEYS, &[], MISSING_IF_IMMUTABLE);
}

#[test]
fn the_oracle_flags_cover_every_flag_the_table_reads() {
    let flags = oracle_flags();
    let common = xs_source("xsCommon.c");
    for line in block(&common, "gxIDStrings[XS_ID_COUNT] = {") {
        if let Some(name) = line.strip_prefix("#if ") {
            assert!(flags.contains_key(name.trim()), "{name}");
        }
    }
}
