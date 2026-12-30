//! `IDENTIFIER_FIRST` and `IDENTIFIER_NEXT` against the `c/moddable` pin
//! they were ported from.
//!
//! `ironhorse-unicode` carries XS's `gxIdentifierFirstTable` and
//! `gxIdentifierNextTable` (`xs/sources/xsCommon.c`) verbatim, and both the
//! lexer and the regexp engine decide identifier syntax from them. The
//! crate's own tests pin a hash of its classification, which moves with the
//! tables; nothing else compares them with XS. This test reads both sources
//! as text (`ironhorse-262` does not depend on `ironhorse-unicode`
//! directly), checks each table's length against its `mxIdentifier...Count`
//! define, compares the tables entry by entry, and compares the
//! out-of-table range `fxIsIdentifierNext` adds after its loop with the one
//! `is_identifier_next` adds. Any other shape in either source fails loudly
//! rather than comparing a guess.
use std::path::PathBuf;

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn read(path: PathBuf) -> String {
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn xs_common() -> String {
    read(manifest_dir().join("../../../c/moddable/xs/sources/xsCommon.c"))
}

fn unicode_lib() -> String {
    read(manifest_dir().join("../ironhorse-unicode/src/lib.rs"))
}

/// The text between `opening` and the first `closing` after it.
fn between<'a>(source: &'a str, opening: &str, closing: &str) -> Result<&'a str, String> {
    let start = source
        .find(opening)
        .ok_or_else(|| format!("{opening:?} not found"))?;
    let body = &source[start + opening.len()..];
    let end = body
        .find(closing)
        .ok_or_else(|| format!("no {closing:?} after {opening:?}"))?;
    Ok(&body[..end])
}

/// The comma-separated decimal `u16` entries of a table body, with `//`
/// comments dropped. Anything that is not a decimal `u16` is an error.
fn entries(body: &str, table: &str) -> Result<Vec<u16>, String> {
    body.lines()
        .map(|line| line.split_once("//").map_or(line, |(code, _)| code))
        .flat_map(|code| code.split(','))
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(|entry| {
            entry
                .parse::<u16>()
                .map_err(|e| format!("{table}: entry {entry:?} is not a decimal u16: {e}"))
        })
        .collect()
}

/// The body of the C or Rust function whose signature is `signature`.
fn function<'a>(source: &'a str, signature: &str) -> Result<&'a str, String> {
    between(source, signature, "\n}\n")
}

/// The constants a function body adds to `s` as `s += N;` statements, in
/// order. The table reads (`s += c_read16(p++);`, `s += table[i] as u32;`)
/// are not constants and are skipped.
fn added_constants(body: &str) -> Vec<u32> {
    body.lines()
        .filter_map(|line| line.trim().strip_prefix("s += ")?.strip_suffix(';'))
        .filter_map(|value| value.parse().ok())
        .collect()
}

/// One XS table: its `#define mx<Name>Count N` and the entries of
/// `gx<Name>Table`, checked to number exactly `N`.
fn xs_table(function_body: &str, name: &str) -> Result<(usize, Vec<u16>), String> {
    let define = format!("#define mx{name}Count ");
    let count = between(function_body, &define, "\n")?;
    let count: usize = count
        .trim()
        .parse()
        .map_err(|e| format!("mx{name}Count {count:?}: {e}"))?;
    let opening =
        format!("static const txU2 gx{name}Table[mx{name}Count] ICACHE_RODATA_ATTR = {{\n");
    let table = entries(
        between(function_body, &opening, "\n\t};")?,
        &format!("gx{name}Table"),
    )?;
    if table.len() != count {
        return Err(format!(
            "gx{name}Table has {} entries but mx{name}Count is {count}",
            table.len()
        ));
    }
    Ok((count, table))
}

/// One Rust table: the entries of `pub static <name>: &[u16] = &[ ... ];`.
fn rust_table(source: &str, name: &str) -> Result<Vec<u16>, String> {
    let opening = format!("pub static {name}: &[u16] = &[\n");
    entries(between(source, &opening, "\n];")?, name)
}

/// Compare one table pair: the Rust table must have the XS count and agree
/// at every index. The first difference names the table, the index and
/// both values.
fn compare_table(
    xs: &str,
    rust: &str,
    xs_function: &str,
    xs_name: &str,
    rust_name: &str,
) -> Result<usize, String> {
    let (count, theirs) = xs_table(function(xs, xs_function)?, xs_name)?;
    let ours = rust_table(rust, rust_name)?;
    if ours.len() != count {
        return Err(format!(
            "{rust_name} has {} entries but mx{xs_name}Count is {count}",
            ours.len()
        ));
    }
    for (index, (our, their)) in ours.iter().zip(&theirs).enumerate() {
        if our != their {
            return Err(format!(
                "{rust_name}[{index}] is {our} where gx{xs_name}Table[{index}] is {their}"
            ));
        }
    }
    Ok(count)
}

/// Compare the constants `fxIsIdentifierNext` and `is_identifier_next`
/// add past the table, and check `fxIsIdentifierFirst` and
/// `is_identifier_first` add none.
fn compare_trailing_ranges(xs: &str, rust: &str) -> Result<Vec<u32>, String> {
    let pairs = [
        (
            "txBoolean fxIsIdentifierFirst(txU4 c)\n",
            "pub fn is_identifier_first(c: u32) -> bool {\n",
        ),
        (
            "txBoolean fxIsIdentifierNext(txU4 c)\n",
            "pub fn is_identifier_next(c: u32) -> bool {\n",
        ),
    ];
    let mut next = Vec::new();
    for (xs_signature, rust_signature) in pairs {
        let theirs = added_constants(function(xs, xs_signature)?);
        let ours = added_constants(function(rust, rust_signature)?);
        if ours != theirs {
            return Err(format!(
                "{} adds {ours:?} past its table where {} adds {theirs:?}",
                rust_signature.trim_end_matches(" {\n"),
                xs_signature.trim_end()
            ));
        }
        next = theirs;
    }
    Ok(next)
}

#[test]
fn identifier_first_matches_xs() {
    let count = compare_table(
        &xs_common(),
        &unicode_lib(),
        "txBoolean fxIsIdentifierFirst(txU4 c)\n",
        "IdentifierFirst",
        "IDENTIFIER_FIRST",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    println!("IDENTIFIER_FIRST matches gxIdentifierFirstTable: {count} entries");
}

#[test]
fn identifier_next_matches_xs() {
    let count = compare_table(
        &xs_common(),
        &unicode_lib(),
        "txBoolean fxIsIdentifierNext(txU4 c)\n",
        "IdentifierNext",
        "IDENTIFIER_NEXT",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    println!("IDENTIFIER_NEXT matches gxIdentifierNextTable: {count} entries");
}

#[test]
fn identifier_next_trailing_range_matches_xs() {
    let added =
        compare_trailing_ranges(&xs_common(), &unicode_lib()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        added,
        [707719, 239],
        "fxIsIdentifierNext no longer adds the one range its table omits"
    );
}

/// The comparison bites: one changed entry in either source, or a changed
/// trailing constant, is reported by table and index.
#[test]
fn a_changed_entry_is_named() {
    let xs = xs_common();
    let rust = unicode_lib();
    let next = "txBoolean fxIsIdentifierNext(txU4 c)\n";

    // `IDENTIFIER_NEXT[2]` is the first `12` in the Rust source.
    let opening = "pub static IDENTIFIER_NEXT: &[u16] = &[\n    36, 0, 12,";
    assert!(
        rust.contains(opening),
        "IDENTIFIER_NEXT no longer opens 36, 0, 12"
    );
    let changed = rust.replacen(
        opening,
        "pub static IDENTIFIER_NEXT: &[u16] = &[\n    36, 0, 13,",
        1,
    );
    assert_eq!(
        compare_table(&xs, &changed, next, "IdentifierNext", "IDENTIFIER_NEXT"),
        Err("IDENTIFIER_NEXT[2] is 13 where gxIdentifierNextTable[2] is 12".into())
    );

    // A dropped entry is a count mismatch.
    let shorter = rust.replacen(
        opening,
        "pub static IDENTIFIER_NEXT: &[u16] = &[\n    36, 0,",
        1,
    );
    assert_eq!(
        compare_table(&xs, &shorter, next, "IdentifierNext", "IDENTIFIER_NEXT"),
        Err("IDENTIFIER_NEXT has 1597 entries but mxIdentifierNextCount is 1598".into())
    );

    // An XS entry changed in place is reported the same way.
    let xs_opening = "ICACHE_RODATA_ATTR = {\n\t\t36,0,29,";
    assert!(
        xs.contains(xs_opening),
        "gxIdentifierFirstTable no longer opens 36,0,29"
    );
    let xs_changed = xs.replacen(xs_opening, "ICACHE_RODATA_ATTR = {\n\t\t36,0,30,", 1);
    assert_eq!(
        compare_table(
            &xs_changed,
            &rust,
            "txBoolean fxIsIdentifierFirst(txU4 c)\n",
            "IdentifierFirst",
            "IDENTIFIER_FIRST"
        ),
        Err("IDENTIFIER_FIRST[2] is 29 where gxIdentifierFirstTable[2] is 30".into())
    );

    let trailing = rust.replacen("s += 239;", "s += 240;", 1);
    assert_eq!(
        compare_trailing_ranges(&xs, &trailing),
        Err(
            "pub fn is_identifier_next(c: u32) -> bool adds [707719, 240] past its table \
             where txBoolean fxIsIdentifierNext(txU4 c) adds [707719, 239]"
                .into()
        )
    );
}
