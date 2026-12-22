//! Pins the compiler's hand-transliterated tables to the XS sources they copy.
//!
//! `ironhorse-compile` carries three tables that decide what the parser accepts
//! and what bytecode the coder emits:
//!
//! - `token_flags_table()`, a copy of `gxTokenFlags` in `xsSyntaxical.c`;
//! - the `XS_CODE_*` ordinals and `OPCODE_NAMES`, copies of the `XS_CODE_*`
//!   enum in `xsCommon.h` (and of the row order of `gxCodeNames`);
//! - `CODE_SIZES`, a copy of `gxCodeSizes` in `xsCommon.c`.
//!
//! `ironhorse-vm/tests/compiler_opcode_contract.rs` checks that the compiler's
//! and the VM's opcode tables agree with each other; this test checks that the
//! compiler's agree with XS at the `c/moddable` pin. It reads the C sources,
//! extracts each initializer and compares entry by entry. Extraction is strict:
//! a missing initializer, an unknown flag name or an unexpected preprocessor
//! directive fails the test rather than comparing a partial table.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use ironhorse_compile::opcodes::{CODE_SIZES, OPCODE_NAMES, XS_CODE_COUNT};
use ironhorse_compile::token_flags_table;

/// The macros the `xs-oracle` build defines (`xs-oracle/build.rs`). Only
/// `#ifdef`/`#ifndef` on these are evaluated; `mx32bitID` is not among them,
/// so XS IDs are two bytes wide, as in the oracle.
const ORACLE_DEFINES: &[&str] = &[
    "INCLUDE_XSPLATFORM",
    "XSPLATFORM",
    "mxLockdown",
    "mxMetering",
    "mxParse",
    "mxRun",
    "mxSloppy",
    "mxSnapshot",
    "mxRegExpUnicodePropertyEscapes",
    "mxStringNormalize",
    "mxMinusZero",
    "mxBoundsCheck",
    "mxModuleStuff",
    "mxCanonicalNaN",
    "mxCESU8",
    "mxStringInfoCacheLength",
];

fn xs_source(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../c/moddable/xs/sources")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!(
            "cannot read {} ({error}); the pin needs the c/moddable submodule",
            path.display()
        )
    })
}

fn compiler_source(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../ironhorse-compile/src")
        .join(name);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("cannot read {} ({error})", path.display()))
}

/// The lines strictly between the line that starts with `opener` and the
/// first following line that starts with `closer`.
fn block<'a>(source: &'a str, opener: &str, closer: &str) -> Vec<&'a str> {
    let mut lines = source.lines();
    lines
        .by_ref()
        .find(|line| line.starts_with(opener))
        .unwrap_or_else(|| panic!("no line starts with `{opener}`"));
    let mut body = Vec::new();
    for line in lines {
        if line.trim_start().starts_with(closer) {
            return body;
        }
        body.push(line);
    }
    panic!("`{opener}` is not closed by `{closer}`");
}

/// Evaluates `#ifdef`, `#ifndef`, `#else` and `#endif` against
/// [`ORACLE_DEFINES`], drops `//` comment lines and blank lines, and returns
/// the trimmed lines that remain. Any other directive fails the test.
fn preprocess<'a>(lines: &[&'a str]) -> Vec<&'a str> {
    let defined: BTreeSet<&str> = ORACLE_DEFINES.iter().copied().collect();
    // One entry per open conditional: whether its current branch is taken.
    let mut stack: Vec<bool> = Vec::new();
    let mut kept = Vec::new();
    for line in lines {
        let line = line.trim();
        if let Some(directive) = line.strip_prefix('#') {
            let mut words = directive.split_whitespace();
            let keyword = words.next().unwrap_or("");
            match keyword {
                "ifdef" | "ifndef" => {
                    let name = words
                        .next()
                        .unwrap_or_else(|| panic!("`{line}` names no macro"));
                    assert!(words.next().is_none(), "unexpected tokens in `{line}`");
                    stack.push(defined.contains(name) == (keyword == "ifdef"));
                }
                "else" => {
                    let top = stack
                        .last_mut()
                        .unwrap_or_else(|| panic!("`#else` without a conditional"));
                    *top = !*top;
                }
                "endif" => {
                    stack
                        .pop()
                        .unwrap_or_else(|| panic!("`#endif` without a conditional"));
                }
                _ => panic!("unsupported directive `{line}` inside an initializer"),
            }
            continue;
        }
        if line.is_empty() || line.starts_with("//") || !stack.iter().all(|taken| *taken) {
            continue;
        }
        kept.push(line);
    }
    assert!(stack.is_empty(), "unterminated conditional");
    kept
}

/// The text inside the first `/* ... */` of `line`, and the rest of the line
/// with that comment removed.
fn split_comment(line: &str) -> (&str, String) {
    let start = line
        .find("/*")
        .unwrap_or_else(|| panic!("no comment in `{line}`"));
    let end = line[start..]
        .find("*/")
        .map(|offset| start + offset)
        .unwrap_or_else(|| panic!("unclosed comment in `{line}`"));
    let rest = format!("{}{}", &line[..start], &line[end + 2..]);
    (line[start + 2..end].trim(), rest)
}

/// An enum's member names in order, from the lines of its body. Members are
/// bare identifiers, the first optionally `= 0`.
fn enum_members(lines: &[&str]) -> Vec<String> {
    let mut members = Vec::new();
    for line in preprocess(lines) {
        let member = line.trim_end_matches(',');
        let member = match member.split_once('=') {
            Some((name, value)) => {
                assert_eq!(value.trim(), "0", "unexpected value in `{line}`");
                assert!(members.is_empty(), "explicit value after the first member");
                name.trim()
            }
            None => member,
        };
        assert!(
            !member.is_empty()
                && member
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_'),
            "unexpected enum member line `{line}`"
        );
        members.push(member.to_owned());
    }
    members
}

#[test]
fn token_flags_match_gx_token_flags() {
    let syntaxical = xs_source("xsSyntaxical.c");
    let script = xs_source("xsScript.h");

    // The flag values, from `#define XS_TOKEN_<FLAG> <number>`.
    let mut flags: BTreeMap<String, u32> = BTreeMap::new();
    for line in syntaxical.lines() {
        let mut words = line.split_whitespace();
        if words.next() != Some("#define") {
            continue;
        }
        let (Some(name), Some(value), None) = (words.next(), words.next(), words.next()) else {
            continue;
        };
        if let (true, Ok(value)) = (name.starts_with("XS_TOKEN_"), value.parse::<u32>()) {
            flags.insert(name.to_owned(), value);
        }
    }
    assert_eq!(
        flags.len(),
        17,
        "flag definitions in xsSyntaxical.c: {flags:?}"
    );

    // The token order, from the enum in xsScript.h.
    let tokens = enum_members(&block(&script, "\tXS_NO_TOKEN = 0,", "XS_TOKEN_COUNT"));
    let tokens: Vec<String> = std::iter::once("XS_NO_TOKEN".to_owned())
        .chain(tokens)
        .collect();

    // The table, one `/* XS_TOKEN_<NAME> */ <flags>` row per token.
    let rows = preprocess(&block(
        &syntaxical,
        "static txTokenFlag gxTokenFlags[XS_TOKEN_COUNT] = {",
        "};",
    ));
    let mut c_table = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let (name, expression) = split_comment(row);
        assert_eq!(
            Some(name),
            tokens.get(index).map(String::as_str),
            "gxTokenFlags row {index} is out of enum order"
        );
        let expression = expression.trim().trim_end_matches(',').trim();
        let value = if expression == "0" {
            0
        } else {
            expression
                .split('|')
                .map(|flag| {
                    let flag = flag.trim();
                    *flags
                        .get(flag)
                        .unwrap_or_else(|| panic!("unknown flag `{flag}` for {name}"))
                })
                .fold(0, |set, flag| set | flag)
        };
        c_table.push((name.to_owned(), value));
    }
    assert_eq!(c_table.len(), tokens.len(), "gxTokenFlags rows vs tokens");

    let rust_table = token_flags_table();
    assert_eq!(
        rust_table.len(),
        c_table.len(),
        "TOKEN_FLAGS has {} entries, gxTokenFlags {}",
        rust_table.len(),
        c_table.len()
    );
    let differences: Vec<String> = c_table
        .iter()
        .zip(rust_table)
        .enumerate()
        .filter(|(_, ((_, c_value), rust_value))| c_value != *rust_value)
        .map(|(index, ((name, c_value), rust_value))| {
            format!("{name} (ordinal {index}): XS {c_value:#x}, Ironhorse {rust_value:#x}")
        })
        .collect();
    assert!(
        differences.is_empty(),
        "TOKEN_FLAGS differs from gxTokenFlags:\n{}",
        differences.join("\n")
    );
}

/// The `XS_CODE_*` names in enum order, `XS_NO_CODE` first.
fn xs_codes() -> Vec<String> {
    let common_h = xs_source("xsCommon.h");
    let codes = enum_members(&block(&common_h, "\tXS_NO_CODE = 0,", "XS_CODE_COUNT"));
    std::iter::once("XS_NO_CODE".to_owned())
        .chain(codes)
        .collect()
}

#[test]
fn opcode_ordinals_and_names_match_the_xs_enum() {
    let codes = xs_codes();
    assert!(
        codes
            .iter()
            .skip(1)
            .all(|code| code.starts_with("XS_CODE_")),
        "unexpected member in the XS_CODE_* enum: {codes:?}"
    );
    assert_eq!(XS_CODE_COUNT, codes.len(), "XS_CODE_COUNT vs the enum");

    // The ordinals are `pub const XS_CODE_<NAME>: i32 = <n>;` lines of the
    // generated opcodes.rs; constants cannot be looked up by name otherwise.
    let opcodes_rs = compiler_source("opcodes.rs");
    let mut ordinals: BTreeMap<&str, usize> = BTreeMap::new();
    for line in opcodes_rs.lines() {
        let Some(rest) = line.strip_prefix("pub const ") else {
            continue;
        };
        let Some((name, value)) = rest.split_once(": i32 = ") else {
            continue;
        };
        if name.starts_with("XS_") {
            let value = value.trim_end_matches(';').parse::<usize>();
            let value = value.unwrap_or_else(|_| panic!("unparsed ordinal in `{line}`"));
            assert!(ordinals.insert(name, value).is_none(), "{name} twice");
        }
    }
    let mut differences = Vec::new();
    for (index, code) in codes.iter().enumerate() {
        match ordinals.remove(code.as_str()) {
            Some(ordinal) if ordinal == index => {}
            Some(ordinal) => differences.push(format!("{code}: XS {index}, Ironhorse {ordinal}")),
            None => differences.push(format!("{code}: no Ironhorse constant")),
        }
        if OPCODE_NAMES[index] != code {
            differences.push(format!(
                "OPCODE_NAMES[{index}]: XS {code}, Ironhorse {}",
                OPCODE_NAMES[index]
            ));
        }
    }
    for (name, ordinal) in ordinals {
        differences.push(format!("{name} = {ordinal}: not in the XS enum"));
    }
    assert!(
        differences.is_empty(),
        "opcodes.rs differs from the XS_CODE_* enum:\n{}",
        differences.join("\n")
    );

    // gxCodeNames rows carry the enum name in a comment, except the first.
    let common_c = xs_source("xsCommon.c");
    let rows = preprocess(&block(
        &common_c,
        "const txString gxCodeNames[XS_CODE_COUNT] = {",
        "};",
    ));
    assert_eq!(rows.len(), codes.len(), "gxCodeNames rows vs the enum");
    assert_eq!(rows[0], "\"\",", "gxCodeNames row 0");
    for (index, row) in rows.iter().enumerate().skip(1) {
        let (name, mnemonic) = split_comment(row);
        assert_eq!(
            name, codes[index],
            "gxCodeNames row {index} is out of enum order"
        );
        let mnemonic = mnemonic.trim();
        assert!(
            mnemonic.starts_with('"') && mnemonic.ends_with("\","),
            "gxCodeNames row {index} is not a string: `{row}`"
        );
    }
}

#[test]
fn code_sizes_match_gx_code_sizes() {
    let codes = xs_codes();
    let common_c = xs_source("xsCommon.c");
    let rows = preprocess(&block(
        &common_c,
        "const txS1 gxCodeSizes[XS_CODE_COUNT] ICACHE_FLASH_ATTR = {",
        "};",
    ));
    assert_eq!(rows.len(), codes.len(), "gxCodeSizes rows vs the enum");
    assert_eq!(CODE_SIZES.len(), rows.len(), "CODE_SIZES vs gxCodeSizes");

    let mut differences = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        // The rows are positional; the comment only names the row. At the pin
        // the comments of rows 44 and 45 are swapped (both sizes are 1), so
        // that one pair is allowed and any other mismatch fails.
        let (comment, size) = split_comment(row);
        let name = codes[index].as_str();
        let swapped = matches!(
            (name, comment),
            ("XS_CODE_CHECK_INSTANCE", "XS_CODE_CLASS")
                | ("XS_CODE_CLASS", "XS_CODE_CHECK_INSTANCE")
        );
        assert!(
            comment == name || swapped,
            "gxCodeSizes row {index} is commented {comment}, but the enum names it {name}"
        );
        let size = size.trim().trim_end_matches(',').trim();
        let size: i8 = size
            .parse()
            .unwrap_or_else(|_| panic!("gxCodeSizes row {index} is not a literal: `{row}`"));
        if CODE_SIZES[index] != size {
            differences.push(format!(
                "{name} (ordinal {index}): XS {size}, Ironhorse {}",
                CODE_SIZES[index]
            ));
        }
    }
    assert!(
        differences.is_empty(),
        "CODE_SIZES differs from gxCodeSizes:\n{}",
        differences.join("\n")
    );
}
