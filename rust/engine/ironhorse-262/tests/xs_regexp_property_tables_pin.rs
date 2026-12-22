//! The regexp engine's Unicode property tables against the `c/moddable` pin
//! they were generated from.
//!
//! `ironhorse-regexp/src/unicode_properties_generated.rs` and
//! `unicode_string_properties_generated.rs` hold the code-point ranges and
//! strings that `\p{...}` matches, and the alias tables that name them. Their
//! headers say they were generated from XS's `xs/sources/xsre.c` at the
//! submodule's commit, with the source's FNV-1a 64 hash. This test holds
//! them to that: it hashes `xsre.c`, then reads it and the generated files
//! as text and compares every `gxCharSet_*` range array, every `gxStrings_*`
//! string array and every alias row with its Rust counterpart, so a failure
//! names the table and the first index that differs.
//!
//! A submodule bump that changes `xsre.c` fails here until the tables are
//! regenerated from the new source and the headers name the new commit and
//! hash. That is the point: the tables cannot drift from the pin silently.
//!
//! The C parser understands only the shapes `xsre.c` uses for these tables
//! and panics on anything else rather than compare a guess.
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::process::Command;

const GENERATED: [&str; 2] = [
    "unicode_properties_generated.rs",
    "unicode_string_properties_generated.rs",
];

/// Each XS alias table and the Rust function that plays its part.
const ALIAS_TABLES: [(&str, &str); 5] = [
    ("Binary_Property", "lookup_binary"),
    ("General_Category", "lookup_general_category"),
    ("Script", "lookup_script"),
    ("Script_Extensions", "lookup_script_extensions"),
    ("String_Property", "lookup_string_property"),
];

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn xsre() -> String {
    let path = manifest_dir().join("../../../c/moddable/xs/sources/xsre.c");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn regexp_source(name: &str) -> String {
    let path = manifest_dir().join("../ironhorse-regexp/src").join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x100_0000_01b3)
    })
}

/// The text between `opening` and the next `closing`, which must exist.
fn body<'a>(source: &'a str, opening: &str, closing: &str) -> &'a str {
    let start = source
        .find(opening)
        .unwrap_or_else(|| panic!("{opening:?} not found"));
    let rest = &source[start + opening.len()..];
    let end = rest
        .find(closing)
        .unwrap_or_else(|| panic!("{opening:?} has no {closing:?}"));
    &rest[..end]
}

/// The string between the first pair of double quotes in `line`.
fn quoted(line: &str) -> &str {
    let (_, rest) = line
        .split_once('"')
        .unwrap_or_else(|| panic!("no string in {line:?}"));
    let (value, _) = rest
        .split_once('"')
        .unwrap_or_else(|| panic!("unterminated string in {line:?}"));
    value
}

fn hex_values(text: &str, table: &str) -> Vec<i32> {
    text.split(',')
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .map(|token| {
            let digits = token
                .strip_prefix("0x")
                .unwrap_or_else(|| panic!("{table}: {token:?} is not hexadecimal"));
            i32::from_str_radix(digits, 16).unwrap_or_else(|e| panic!("{table}: {token:?}: {e}"))
        })
        .collect()
}

/// The `#define mx<name> N` length XS declares for a table.
fn xs_length(source: &str, name: &str) -> usize {
    let define = format!("\n#define mx{name} ");
    let line = body(source, &define, "\n");
    line.trim()
        .parse()
        .unwrap_or_else(|e| panic!("mx{name} {line:?}: {e}"))
}

/// Every `gxCharSet_<name>` integer array in `xsre.c`, by `<name>`. A name
/// defined as `C_NULL` is an empty table.
fn xs_char_sets(source: &str) -> BTreeMap<String, Vec<i32>> {
    const OPENING: &str = "static const txInteger ICACHE_RODATA_ATTR gxCharSet_";
    let mut tables = BTreeMap::new();
    for (start, _) in source.match_indices(OPENING) {
        let rest = &source[start + OPENING.len()..];
        let name = &rest[..rest.find('[').expect("array bound")];
        let header = format!("{name}[mxCharSet_{name}] = {{\n");
        assert!(
            rest.starts_with(&header),
            "gxCharSet_{name} is not in the expected shape"
        );
        let values = hex_values(body(rest, &header, "\n};"), &format!("gxCharSet_{name}"));
        assert_eq!(
            values.len(),
            xs_length(source, &format!("CharSet_{name}")),
            "gxCharSet_{name} length differs from mxCharSet_{name}"
        );
        assert!(
            tables.insert(name.to_owned(), values).is_none(),
            "gxCharSet_{name} defined twice"
        );
    }
    for line in source.lines() {
        if let Some(rest) = line.strip_prefix("#define gxCharSet_") {
            let name = rest
                .strip_suffix(" C_NULL")
                .unwrap_or_else(|| panic!("unexpected {line:?}"));
            assert_eq!(xs_length(source, &format!("CharSet_{name}")), 0, "{line}");
            assert!(
                tables.insert(name.to_owned(), Vec::new()).is_none(),
                "gxCharSet_{name} defined twice"
            );
        }
    }
    assert_eq!(
        source
            .matches("txInteger ICACHE_RODATA_ATTR gxCharSet_")
            .count(),
        source.matches(OPENING).count(),
        "a gxCharSet_ integer array is not in the expected shape"
    );
    tables
}

/// Decodes the C string literals of a `gxStrings_<name>` body: plain ASCII
/// and `\xHH` byte escapes, as `xsre.c` writes them.
fn c_strings(text: &str, table: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut strings = Vec::new();
    let mut offset = 0;
    while offset < bytes.len() {
        match bytes[offset] {
            b'"' => {}
            b',' | b' ' | b'\t' | b'\n' | b'\r' => {
                offset += 1;
                continue;
            }
            other => panic!("{table}: unexpected byte {other:#x} between strings"),
        }
        offset += 1;
        let mut decoded = Vec::new();
        while bytes[offset] != b'"' {
            if bytes[offset] == b'\\' {
                assert_eq!(bytes[offset + 1], b'x', "{table}: only \\x escapes");
                let hex = std::str::from_utf8(&bytes[offset + 2..offset + 4]).unwrap();
                decoded
                    .push(u8::from_str_radix(hex, 16).unwrap_or_else(|e| panic!("{table}: {e}")));
                offset += 4;
            } else {
                decoded.push(bytes[offset]);
                offset += 1;
            }
        }
        offset += 1;
        strings.push(String::from_utf8(decoded).unwrap_or_else(|e| panic!("{table}: {e}")));
    }
    strings
}

fn xs_strings(source: &str, name: &str) -> Vec<String> {
    let header = format!(
        "static const txString ICACHE_RODATA_ATTR gxStrings_{name}[mxStrings_{name}] = {{\n"
    );
    let strings = c_strings(body(source, &header, "\n};"), &format!("gxStrings_{name}"));
    assert_eq!(
        strings.len(),
        xs_length(source, &format!("Strings_{name}")),
        "gxStrings_{name} length differs from mxStrings_{name}"
    );
    strings
}

/// The rows of an XS alias table: each accepted name and the `gxCharSet_`
/// (and, for string properties, `gxStrings_`) table it selects.
fn xs_aliases(source: &str, table: &str) -> BTreeMap<String, Vec<String>> {
    let header = format!(" ICACHE_RODATA_ATTR gxCharSet_{table}[mxCharSet_{table}] = {{\n");
    let rows = body(source, &header, "\n};");
    let mut aliases = BTreeMap::new();
    for line in rows.lines() {
        let fields: Vec<&str> = line
            .trim()
            .strip_prefix("{ \"")
            .and_then(|l| l.strip_suffix(" },"))
            .unwrap_or_else(|| panic!("gxCharSet_{table}: unexpected row {line:?}"))
            .split(", ")
            .collect();
        let alias = fields[0]
            .strip_suffix('"')
            .unwrap_or_else(|| panic!("gxCharSet_{table}: {line:?}"));
        let targets: Vec<String> = fields[1..]
            .chunks(2)
            .map(|pair| {
                let [length, array] = pair else {
                    panic!("gxCharSet_{table}: {line:?}");
                };
                let array = array
                    .strip_prefix("gxCharSet_")
                    .or_else(|| array.strip_prefix("gxStrings_"))
                    .unwrap_or_else(|| panic!("gxCharSet_{table}: {line:?}"));
                assert!(
                    length.ends_with(&format!("_{array}")),
                    "gxCharSet_{table}: {line:?} pairs a length with another table"
                );
                array.to_owned()
            })
            .collect();
        assert!(
            aliases.insert(alias.to_owned(), targets).is_none(),
            "gxCharSet_{table}: {alias:?} twice"
        );
    }
    assert_eq!(
        aliases.len(),
        xs_length(source, &format!("CharSet_{table}")),
        "gxCharSet_{table} row count differs from mxCharSet_{table}"
    );
    aliases
}

/// Every `static NAME: &[i32]` array in the generated files, by `NAME`.
fn rust_char_sets() -> BTreeMap<String, Vec<i32>> {
    let mut tables = BTreeMap::new();
    for file in GENERATED {
        let source = regexp_source(file);
        for line in source.lines() {
            let Some(rest) = line.strip_prefix("static ") else {
                continue;
            };
            let Some(name) = rest.strip_suffix(": &[i32] = &[") else {
                continue;
            };
            let opening = format!("\n{line}");
            let values = hex_values(body(&source, &opening, "\n];"), name);
            assert!(
                tables.insert(name.to_owned(), values).is_none(),
                "{name} defined twice"
            );
        }
        assert_eq!(
            source.matches(": &[i32] = &[").count(),
            source.matches("\nstatic ").count() - source.matches(": &[&str] = &[").count(),
            "{file}: a static table is not in the expected shape"
        );
    }
    tables
}

/// Decodes the Rust string literals the generator writes: printable ASCII,
/// `\\`, `\"` and `\u{...}`.
fn rust_string(literal: &str, table: &str) -> String {
    let mut decoded = String::new();
    let mut chars = literal.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            decoded.push(c);
            continue;
        }
        match chars.next() {
            Some('\\') => decoded.push('\\'),
            Some('"') => decoded.push('"'),
            Some('u') => {
                assert_eq!(chars.next(), Some('{'), "{table}: {literal:?}");
                let digits: String = chars.by_ref().take_while(|&c| c != '}').collect();
                let code = u32::from_str_radix(&digits, 16)
                    .unwrap_or_else(|e| panic!("{table}: {literal:?}: {e}"));
                decoded.push(
                    char::from_u32(code)
                        .unwrap_or_else(|| panic!("{table}: {literal:?}: not a scalar")),
                );
            }
            other => panic!("{table}: unexpected escape {other:?} in {literal:?}"),
        }
    }
    decoded
}

fn rust_strings(source: &str, name: &str) -> Vec<String> {
    let opening = format!("\nstatic {name}: &[&str] = &[\n");
    body(source, &opening, "\n];")
        .lines()
        .map(|line| {
            let literal = line
                .trim()
                .strip_prefix('"')
                .and_then(|l| l.strip_suffix("\","))
                .unwrap_or_else(|| panic!("{name}: unexpected line {line:?}"));
            rust_string(literal, name)
        })
        .collect()
}

/// The arms of a generated `lookup_*` function: each accepted name and the
/// static tables it returns.
fn rust_aliases(function: &str) -> BTreeMap<String, Vec<String>> {
    let opening = format!("pub(super) fn {function}(name: &str) -> ");
    let source = GENERATED
        .iter()
        .map(|file| regexp_source(file))
        .find(|source| source.contains(&opening))
        .unwrap_or_else(|| panic!("{function} not found"));
    let arms = body(&source, &opening, "\n        _ => None,");
    let mut aliases = BTreeMap::new();
    for line in arms.lines().skip(2) {
        let (alias, result) = line
            .trim()
            .split_once(" => ")
            .unwrap_or_else(|| panic!("{function}: unexpected arm {line:?}"));
        let alias = alias
            .strip_prefix('"')
            .and_then(|a| a.strip_suffix('"'))
            .unwrap_or_else(|| panic!("{function}: unexpected arm {line:?}"));
        let targets = result
            .strip_prefix("Some(")
            .and_then(|r| r.strip_suffix("),"))
            .unwrap_or_else(|| panic!("{function}: unexpected arm {line:?}"));
        let targets = targets
            .trim_start_matches('(')
            .trim_end_matches(')')
            .split(", ")
            .map(str::to_owned)
            .collect();
        assert!(
            aliases.insert(alias.to_owned(), targets).is_none(),
            "{function}: {alias:?} twice"
        );
    }
    aliases
}

/// The Rust name the generator gives an XS range table.
fn rust_name(xs_name: &str) -> String {
    xs_name.to_ascii_uppercase()
}

/// Names the first index at which two tables differ, or their lengths.
fn assert_same<T: PartialEq + std::fmt::Debug>(
    xs: &str,
    xs_values: &[T],
    rust: &str,
    rust_values: &[T],
) {
    if let Some(index) =
        (0..xs_values.len().min(rust_values.len())).find(|&i| xs_values[i] != rust_values[i])
    {
        panic!(
            "{rust} differs from {xs} at index {index}: {:#x?} in Rust, {:#x?} in XS",
            rust_values[index], xs_values[index]
        );
    }
    assert_eq!(
        rust_values.len(),
        xs_values.len(),
        "{rust} has {} entries, {xs} has {}",
        rust_values.len(),
        xs_values.len()
    );
}

/// The gitlink the checkout records for `c/moddable`.
fn submodule_commit() -> String {
    let root = manifest_dir().join("../../..");
    let output = Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["ls-files", "--stage", "--", "c/moddable"])
        .output()
        .expect("run git ls-files");
    assert!(output.status.success(), "git ls-files failed");
    let line = String::from_utf8(output.stdout).expect("git output is UTF-8");
    let fields: Vec<&str> = line.split_whitespace().collect();
    match fields[..] {
        ["160000", commit, _, "c/moddable"] => commit.to_owned(),
        _ => panic!("c/moddable is not a gitlink: {line:?}"),
    }
}

#[test]
fn generated_headers_name_the_pinned_source() {
    let path = manifest_dir().join("../../../c/moddable/xs/sources/xsre.c");
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let hash = format!("{:016x}", fnv1a64(&bytes));
    let commit = submodule_commit();
    for file in GENERATED {
        let source = regexp_source(file);
        let mut lines = source.lines();
        assert_eq!(
            lines.next(),
            Some(format!("// Generated from Moddable XS {commit} xsre.c.").as_str()),
            "{file} does not name the c/moddable commit"
        );
        assert_eq!(
            lines.next(),
            Some(format!("// Source FNV-1a 64: {hash}. Do not edit by hand.").as_str()),
            "{file} does not record the FNV-1a 64 of xsre.c"
        );
    }
    println!("xsre.c FNV-1a 64 {hash} at c/moddable {commit}");
}

#[test]
fn range_tables_match_xs() {
    let source = xsre();
    let xs = xs_char_sets(&source);
    let rust = rust_char_sets();
    let string_rows = xs_aliases(&source, "String_Property");
    let string_arms = rust_aliases("lookup_string_property");

    let mut pairs: Vec<(String, String)> = Vec::new();
    let mut by_string_property = BTreeSet::new();
    for (name, targets) in &string_rows {
        let rust_targets = string_arms
            .get(name)
            .unwrap_or_else(|| panic!("lookup_string_property lacks {name:?}"));
        pairs.push((targets[0].clone(), rust_targets[0].clone()));
        by_string_property.insert(targets[0].clone());
    }
    for name in xs.keys() {
        if rust.contains_key(&rust_name(name)) {
            pairs.push((name.clone(), rust_name(name)));
        } else {
            assert!(
                by_string_property.contains(name),
                "gxCharSet_{name} has no Rust table {}",
                rust_name(name)
            );
        }
    }
    let paired: BTreeSet<&str> = pairs.iter().map(|(_, r)| r.as_str()).collect();
    assert_eq!(
        paired.len(),
        pairs.len(),
        "a Rust table pairs with two XS tables"
    );
    let unpaired: Vec<&String> = rust
        .keys()
        .filter(|r| !paired.contains(r.as_str()))
        .collect();
    assert!(
        unpaired.is_empty(),
        "Rust tables with no XS table: {unpaired:?}"
    );

    for (xs_name, rust_name) in &pairs {
        assert_same(
            &format!("gxCharSet_{xs_name}"),
            &xs[xs_name],
            rust_name,
            &rust[rust_name],
        );
    }
    println!(
        "{} range tables match: {} by name, {} string-property code points",
        pairs.len(),
        pairs.len() - string_rows.len(),
        string_rows.len()
    );
}

#[test]
fn string_tables_match_xs() {
    let source = xsre();
    let rust_source = regexp_source("unicode_string_properties_generated.rs");
    let string_rows = xs_aliases(&source, "String_Property");
    let string_arms = rust_aliases("lookup_string_property");
    let mut count = 0;
    for (name, targets) in &string_rows {
        let xs_name = &targets[1];
        let rust_name = &string_arms
            .get(name)
            .unwrap_or_else(|| panic!("lookup_string_property lacks {name:?}"))[1];
        let xs = xs_strings(&source, xs_name);
        count += xs.len();
        assert_same(
            &format!("gxStrings_{xs_name}"),
            &xs,
            rust_name,
            &rust_strings(&rust_source, rust_name),
        );
    }
    let defined = rust_source.matches(": &[&str] = &[").count();
    assert_eq!(
        defined,
        string_rows.len(),
        "the generated file defines {defined} string tables for {} string properties",
        string_rows.len()
    );
    println!("{} string tables match, {count} strings", string_rows.len());
}

#[test]
fn alias_tables_match_xs() {
    let source = xsre();
    let mut rows = 0;
    for (table, function) in ALIAS_TABLES {
        let xs = xs_aliases(&source, table);
        let rust = rust_aliases(function);
        let only_xs: Vec<&String> = xs.keys().filter(|a| !rust.contains_key(*a)).collect();
        let only_rust: Vec<&String> = rust.keys().filter(|a| !xs.contains_key(*a)).collect();
        assert!(
            only_xs.is_empty() && only_rust.is_empty(),
            "gxCharSet_{table} and {function} disagree: only XS accepts {only_xs:?}, \
             only Rust accepts {only_rust:?}"
        );
        for (alias, xs_targets) in &xs {
            let rust_targets = &rust[alias];
            if table == "String_Property" {
                assert_eq!(rust_targets.len(), 2, "{function}: {alias:?}");
                assert_eq!(xs_targets.len(), 2, "gxCharSet_{table}: {alias:?}");
            } else {
                let expected: Vec<String> = xs_targets.iter().map(|t| rust_name(t)).collect();
                assert_eq!(
                    rust_targets, &expected,
                    "{function}: {alias:?} selects another table than gxCharSet_{table}"
                );
            }
        }
        rows += xs.len();
    }
    println!(
        "{rows} alias rows match across {} tables",
        ALIAS_TABLES.len()
    );
}

#[test]
fn property_name_dispatch_matches_xs() {
    let source = xsre();
    let xs_body = body(
        &source,
        "void* fxCharSetUnicodeProperty(txPatternParser* parser)\n{",
        "\n}\n",
    );
    let dispatch = body(xs_body, "\tif (value) {\n", "\n\t}\n\telse {");
    let mut xs: BTreeMap<String, String> = BTreeMap::new();
    let mut lines = dispatch.lines();
    while let Some(condition) = lines.next() {
        let search = lines.next().expect("a search follows each condition");
        let table = body(search, "c_bsearch(value, gxCharSet_", ",");
        let names: Vec<&str> = condition
            .split("c_strcmp(name, ")
            .skip(1)
            .map(quoted)
            .collect();
        assert!(!names.is_empty(), "unexpected dispatch line {condition:?}");
        for name in names {
            xs.insert(name.to_owned(), table.to_owned());
        }
    }

    let rust_source = regexp_source("unicode_property.rs");
    let arms = body(
        &rust_source,
        "Some(value) => match name {\n",
        "\n            _ => None,",
    );
    let mut rust: BTreeMap<String, String> = BTreeMap::new();
    for line in arms.lines() {
        let (names, call) = line
            .trim()
            .split_once(" => ")
            .unwrap_or_else(|| panic!("unexpected lookup arm {line:?}"));
        let function = call
            .strip_suffix("(value),")
            .unwrap_or_else(|| panic!("unexpected lookup arm {line:?}"));
        let (table, _) = ALIAS_TABLES
            .iter()
            .find(|(_, f)| *f == function)
            .unwrap_or_else(|| panic!("{function} is not an alias table"));
        for name in names.split(" | ") {
            rust.insert(quoted(name).to_owned(), (*table).to_owned());
        }
    }
    assert_eq!(
        rust, xs,
        "unicode_property::lookup and XS accept different property names"
    );

    let bare = body(xs_body, "\telse {\n", "\n\t}\n");
    let xs_order: Vec<&str> = bare
        .split("c_bsearch(name, gxCharSet_")
        .skip(1)
        .map(|rest| &rest[..rest.find(',').expect("bsearch arguments")])
        .collect();
    assert_eq!(
        xs_order,
        ["General_Category", "Binary_Property", "String_Property"],
        "XS searches a lone property name in another order"
    );
    assert!(
        rust_source
            .contains("None => lookup_general_category(name).or_else(|| lookup_binary(name)),"),
        "unicode_property::lookup no longer searches a lone name as General_Category, \
         then Binary_Property, as XS does"
    );
    println!("{} property names dispatch as in XS", xs.len());
}
