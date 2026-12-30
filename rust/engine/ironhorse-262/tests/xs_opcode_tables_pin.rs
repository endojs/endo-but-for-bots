//! The VM's opcode table against the `c/moddable` pin it was copied from.
//!
//! `ironhorse_vm::opcode` is a copy of three XS tables: the `XS_CODE_*` enum
//! of `xs/sources/xsCommon.h`, whose discriminants are the bytecode byte
//! values, and `gxCodeNames` and `gxCodeSizes` of `xs/sources/xsCommon.c`.
//! Every byte-identity check in the engine assumes the copy is right, so a
//! pin bump that renumbers an opcode or changes an operand width would
//! otherwise surface as a sweep of divergent files with no pointer to the
//! cause. `compiler_opcode_contract.rs` checks the compiler's copy against
//! this one; this test checks this one against XS.
//!
//! One entry of `gxCodeSizes` sits under `#ifdef mx32bitID`. The test
//! resolves it the way the XS oracle is built: defined only if
//! `xs-oracle/build.rs` or its platform header defines it, which at the pin
//! neither does, so the oracle and the VM use 2-byte ids.
use std::collections::BTreeSet;
use std::path::PathBuf;

use ironhorse_vm::opcode::{Opcode, CODE_NAMES, CODE_SIZES, ID_SIZE, XS_CODE_COUNT};

/// `gxCodeSizes` entries whose comment names a different opcode than the
/// enum has at that index, as (index, comment). At the pin, XS's comments
/// swap `XS_CODE_CLASS` and `XS_CODE_CHECK_INSTANCE`; both sizes are 1, so
/// the values agree with the enum order either way. Any other mismatch
/// means the parse lost alignment, and fails.
const MISLABELED_SIZES: &[(usize, &str)] = &[(44, "XS_CODE_CLASS"), (45, "XS_CODE_CHECK_INSTANCE")];

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// `xsCommon.h` and `xsCommon.c` at the gitlink, or `None` with a message
/// when the submodule is not checked out.
fn xs_sources() -> Option<(String, String)> {
    let directory = manifest_dir().join("../../../c/moddable/xs/sources");
    let read = |name: &str| std::fs::read_to_string(directory.join(name)).ok();
    match (read("xsCommon.h"), read("xsCommon.c")) {
        (Some(header), Some(common)) => Some((header, common)),
        _ => {
            eprintln!(
                "c/moddable is not checked out at {}; skipping the XS opcode table pin",
                directory.display()
            );
            None
        }
    }
}

/// The lines after `opening` up to the closing `};`, trimmed, without blank
/// lines and `//` comment lines.
fn block<'a>(source: &'a str, opening: &str) -> Vec<&'a str> {
    let start = source
        .find(opening)
        .unwrap_or_else(|| panic!("{opening:?} not found"));
    let body = &source[start + opening.len()..];
    let end = body.find("\n};").expect("block end");
    body[..end]
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("//"))
        .collect()
}

/// The macros the oracle build defines whose names start with `mx`: each
/// `.define("mx...", ...)` in `xs-oracle/build.rs` and each `#define mx...`
/// in its platform header.
fn oracle_defines() -> BTreeSet<String> {
    let oracle = manifest_dir().join("../xs-oracle");
    let mut defines = BTreeSet::new();
    let build = std::fs::read_to_string(oracle.join("build.rs")).expect("xs-oracle/build.rs");
    for line in build.lines() {
        if let Some(rest) = line.trim().strip_prefix(".define(\"mx") {
            let (name, _) = rest.split_once('"').expect("define name closes");
            defines.insert(format!("mx{name}"));
        }
    }
    let platform = std::fs::read_to_string(oracle.join("csrc/xsoracle-platform.h"))
        .expect("xs-oracle/csrc/xsoracle-platform.h");
    for line in platform.lines() {
        if let Some(rest) = line.trim().strip_prefix("#define mx") {
            let name = rest.split_whitespace().next().expect("define name");
            defines.insert(format!("mx{name}"));
        }
    }
    defines
}

/// The lines of a block that `defines` select. Only one level of
/// `#ifdef NAME ... [#else ...] #endif` is understood; any other directive
/// fails loudly rather than comparing a guess.
fn selected<'a>(lines: &[&'a str], defines: &BTreeSet<String>) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut condition: Option<bool> = None;
    for &line in lines {
        if let Some(name) = line.strip_prefix("#ifdef ") {
            assert!(condition.is_none(), "nested #ifdef at {line:?}");
            condition = Some(defines.contains(name.trim()));
        } else if line == "#else" {
            let on = condition.expect("#else without #ifdef");
            condition = Some(!on);
        } else if line == "#endif" {
            assert!(condition.take().is_some(), "#endif without #ifdef");
        } else if line.starts_with('#') {
            panic!("unsupported directive {line:?}");
        } else if condition != Some(false) {
            out.push(line);
        }
    }
    assert!(condition.is_none(), "unterminated #ifdef");
    out
}

/// Split a leading `/* ... */` comment off `line`: the comment's text, if
/// any, and the rest, both trimmed.
fn leading_comment(line: &str) -> (Option<&str>, &str) {
    match line.strip_prefix("/*") {
        Some(rest) => {
            let (comment, rest) = rest.split_once("*/").expect("comment closes");
            (Some(comment.trim()), rest.trim())
        }
        None => (None, line),
    }
}

/// The `XS_*` names of the opcode enum in order, `XS_NO_CODE` first,
/// without `XS_CODE_COUNT`.
fn xs_code_enum(header: &str) -> Vec<String> {
    let lines = block(header, "enum {\n\tXS_NO_CODE = 0,");
    let count_at = lines
        .iter()
        .position(|&l| l == "XS_CODE_COUNT")
        .expect("XS_CODE_COUNT in the opcode enum");
    assert_eq!(
        count_at + 1,
        lines.len(),
        "entries after XS_CODE_COUNT: {:?}",
        &lines[count_at + 1..]
    );
    let mut names = vec!["XS_NO_CODE".to_string()];
    for line in &lines[..count_at] {
        let name = line
            .strip_suffix(',')
            .unwrap_or_else(|| panic!("unexpected opcode enum entry {line:?}"));
        assert!(
            name.starts_with("XS_CODE_")
                && name
                    .bytes()
                    .all(|b| b == b'_' || b.is_ascii_uppercase() || b.is_ascii_digit()),
            "unexpected opcode enum entry {line:?}"
        );
        names.push(name.to_string());
    }
    names
}

/// `gxCodeNames`, each entry with the opcode name its comment gives.
fn xs_code_names(common: &str) -> Vec<(Option<String>, String)> {
    block(common, "gxCodeNames[XS_CODE_COUNT] = {")
        .into_iter()
        .map(|line| {
            let (comment, rest) = leading_comment(line);
            let literal = rest.strip_suffix(',').unwrap_or(rest);
            let inner = literal
                .strip_prefix('"')
                .and_then(|l| l.strip_suffix('"'))
                .unwrap_or_else(|| panic!("not a string literal: {line:?}"));
            assert!(!inner.contains('\\'), "unsupported escape in {line:?}");
            (comment.map(String::from), inner.to_string())
        })
        .collect()
}

/// `gxCodeSizes` as the oracle builds it, each entry with the opcode name
/// its comment gives.
fn xs_code_sizes(common: &str, defines: &BTreeSet<String>) -> Vec<(String, i8)> {
    let lines = block(common, "gxCodeSizes[XS_CODE_COUNT] ICACHE_FLASH_ATTR = {");
    selected(&lines, defines)
        .into_iter()
        .map(|line| {
            let entry = line.strip_suffix(',').unwrap_or(line);
            let (value, comment) = entry
                .split_once("/*")
                .unwrap_or_else(|| panic!("size entry without a name comment: {line:?}"));
            let name = comment
                .strip_suffix("*/")
                .unwrap_or_else(|| panic!("comment does not close: {line:?}"))
                .trim();
            let value: i8 = value
                .trim()
                .parse()
                .unwrap_or_else(|e| panic!("size {value:?} in {line:?}: {e}"));
            (name.to_string(), value)
        })
        .collect()
}

#[test]
fn the_oracle_build_uses_the_id_width_the_vm_assumes() {
    let id_size = if oracle_defines().contains("mx32bitID") {
        4
    } else {
        2
    };
    assert_eq!(
        ID_SIZE, id_size,
        "the oracle builds XS with {id_size}-byte ids but opcode::ID_SIZE is {ID_SIZE}"
    );
}

#[test]
fn opcode_tables_match_the_xs_sources_at_the_pin() {
    let Some((header, common)) = xs_sources() else {
        return;
    };
    let names = xs_code_enum(&header);
    let mnemonics = xs_code_names(&common);
    let sizes = xs_code_sizes(&common, &oracle_defines());

    assert_eq!(
        names.len(),
        XS_CODE_COUNT,
        "XS_CODE_COUNT is {} in xsCommon.h but {XS_CODE_COUNT} in opcode.rs",
        names.len()
    );
    assert_eq!(mnemonics.len(), names.len(), "gxCodeNames length");
    assert_eq!(sizes.len(), names.len(), "gxCodeSizes length");
    assert_eq!(CODE_NAMES.len(), XS_CODE_COUNT);
    assert_eq!(CODE_SIZES.len(), XS_CODE_COUNT);

    // The comments in `xsCommon.c` name each entry's opcode. Checking them
    // against the enum proves the parse kept the tables aligned, including
    // across the `#ifdef mx32bitID` pair.
    for (i, name) in names.iter().enumerate() {
        if let Some(comment) = &mnemonics[i].0 {
            assert_eq!(comment, name, "gxCodeNames[{i}] is commented {comment}");
        }
    }
    let mislabeled: Vec<(usize, &str)> = sizes
        .iter()
        .zip(&names)
        .enumerate()
        .filter(|(_, ((comment, _), name))| comment != *name)
        .map(|(i, ((comment, _), _))| (i, comment.as_str()))
        .collect();
    assert_eq!(
        mislabeled, MISLABELED_SIZES,
        "gxCodeSizes entries whose comment names another opcode, as (index, comment)"
    );

    for (i, name) in names.iter().enumerate() {
        let byte = u8::try_from(i).expect("opcode fits a byte");
        let opcode = Opcode::from_u8(byte)
            .unwrap_or_else(|| panic!("Opcode::from_u8({i}) is None where XS has {name}"));
        assert_eq!(opcode as usize, i, "Opcode::from_u8({i}) is {opcode:?}");
        assert_eq!(
            format!("{opcode:?}"),
            *name,
            "opcode {i} is {opcode:?} in opcode.rs where XS has {name}"
        );
        let mnemonic = &mnemonics[i].1;
        assert_eq!(
            opcode.name(),
            mnemonic,
            "opcode {i} ({name}) is named {:?} in opcode.rs where gxCodeNames has {mnemonic:?}",
            opcode.name()
        );
        let size = sizes[i].1;
        assert_eq!(
            opcode.size(),
            size,
            "opcode {i} ({name}) has size {} in opcode.rs where gxCodeSizes has {size}",
            opcode.size()
        );
    }
    for byte in u8::try_from(XS_CODE_COUNT).expect("count fits a byte")..=u8::MAX {
        assert_eq!(
            Opcode::from_u8(byte),
            None,
            "Opcode::from_u8({byte}) decodes past XS_CODE_COUNT"
        );
    }
}
