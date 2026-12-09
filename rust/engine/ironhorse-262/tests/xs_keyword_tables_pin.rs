//! The lexer's keyword tables against the `c/moddable` pin they mirror.
//!
//! `KEYWORDS` and `STRICT_KEYWORDS` in `ironhorse-compile/src/token.rs` are
//! copies of `gxKeywords` and `gxStrictKeywords` in
//! `xs/sources/xsLexical.c`. Both lexers binary-search them, so a word
//! added, removed or renamed on either side changes which identifiers are
//! reserved, and a table that falls out of order makes the search miss
//! words that are present. No other test reads the tables from outside the
//! lexer.
//!
//! The `token` module is `pub(crate)`, so this test reads `token.rs` as
//! text, as it reads `xsLexical.c`. If the statics are renamed or moved,
//! follow them in `RUST_TABLES` below; the row shape is all the test needs.
use std::path::PathBuf;

/// Each Rust table's opening line in `token.rs`, paired with the XS table's
/// opening line and the name of its `#define`d row count in `xsLexical.c`.
const TABLES: &[(&str, &str, &str)] = &[
    (
        "pub static KEYWORDS: &[(&str, Token)] = &[",
        "gxKeywords[XS_KEYWORD_COUNT] = {",
        "XS_KEYWORD_COUNT",
    ),
    (
        "pub static STRICT_KEYWORDS: &[(&str, Token)] = &[",
        "gxStrictKeywords[XS_STRICT_KEYWORD_COUNT] = {",
        "XS_STRICT_KEYWORD_COUNT",
    ),
];

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn read(path: PathBuf) -> String {
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn xs_lexical() -> String {
    read(manifest_dir().join("../../../c/moddable/xs/sources/xsLexical.c"))
}

fn token_rs() -> String {
    read(manifest_dir().join("../ironhorse-compile/src/token.rs"))
}

/// The non-empty lines between `opening` and the first line that starts
/// with `closing`.
fn block<'a>(source: &'a str, opening: &str, closing: &str) -> Vec<&'a str> {
    let start = source
        .find(opening)
        .unwrap_or_else(|| panic!("{opening:?} not found"));
    let body = &source[start + opening.len()..];
    let end = body
        .find(closing)
        .unwrap_or_else(|| panic!("end of {opening:?} not found"));
    body[..end]
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect()
}

/// The value of `#define <name> <n>` in `source`.
fn define(source: &str, name: &str) -> usize {
    let prefix = format!("#define {name} ");
    source
        .lines()
        .find_map(|line| line.trim().strip_prefix(&prefix))
        .unwrap_or_else(|| panic!("{prefix:?} not found"))
        .trim()
        .parse()
        .unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// `{ "word", XS_TOKEN_NAME },` as `("word", "NAME")`.
fn xs_row(line: &str) -> (String, String) {
    let inner = line
        .trim_end_matches(',')
        .trim()
        .strip_prefix('{')
        .and_then(|rest| rest.strip_suffix('}'))
        .unwrap_or_else(|| panic!("not an XS keyword row: {line:?}"));
    let (word, token) = inner
        .split_once(',')
        .unwrap_or_else(|| panic!("not an XS keyword row: {line:?}"));
    let word = word.trim().trim_matches('"');
    let name = token
        .trim()
        .strip_prefix("XS_TOKEN_")
        .unwrap_or_else(|| panic!("no XS_TOKEN_ in {line:?}"));
    (word.to_string(), name.to_string())
}

/// `("word", Token::Name),` as `("word", "NAME")`, the variant upper-cased
/// to compare with the XS token name.
fn rust_row(line: &str) -> (String, String) {
    let inner = line
        .trim_end_matches(',')
        .trim()
        .strip_prefix('(')
        .and_then(|rest| rest.strip_suffix(')'))
        .unwrap_or_else(|| panic!("not a Rust keyword row: {line:?}"));
    let (word, token) = inner
        .split_once(',')
        .unwrap_or_else(|| panic!("not a Rust keyword row: {line:?}"));
    let word = word.trim().trim_matches('"');
    let name = token
        .trim()
        .strip_prefix("Token::")
        .unwrap_or_else(|| panic!("no Token:: in {line:?}"));
    (word.to_string(), name.to_ascii_uppercase())
}

fn assert_strictly_sorted(table: &str, rows: &[(String, String)]) {
    for (index, pair) in rows.windows(2).enumerate() {
        assert!(
            pair[0].0 < pair[1].0,
            "{table}: row {index} {:?} is not before row {} {:?}; \
             the binary search needs the words strictly ascending",
            pair[0],
            index + 1,
            pair[1],
        );
    }
}

#[test]
fn keyword_tables_match_xs_lexical() {
    let xs = xs_lexical();
    let rust = token_rs();
    for &(rust_opening, xs_opening, count_name) in TABLES {
        let count = define(&xs, count_name);
        let xs_rows: Vec<_> = block(&xs, xs_opening, "};")
            .into_iter()
            .map(xs_row)
            .collect();
        let rust_rows: Vec<_> = block(&rust, rust_opening, "];")
            .into_iter()
            .map(rust_row)
            .collect();
        assert_eq!(
            xs_rows.len(),
            count,
            "{xs_opening} has {} rows, {count_name} is {count}",
            xs_rows.len(),
        );
        assert_eq!(
            rust_rows.len(),
            count,
            "{rust_opening} has {} rows, {count_name} is {count}",
            rust_rows.len(),
        );
        assert_strictly_sorted("xsLexical.c", &xs_rows);
        assert_strictly_sorted("token.rs", &rust_rows);
        for (index, (xs_row, rust_row)) in xs_rows.iter().zip(&rust_rows).enumerate() {
            assert_eq!(
                rust_row, xs_row,
                "{count_name} row {index}: token.rs has {rust_row:?}, xsLexical.c has {xs_row:?}",
            );
        }
        println!("{count_name} = {count}: {count} rows equal in order, both sorted");
    }
}
