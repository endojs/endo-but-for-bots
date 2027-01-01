//! Quantifier bounds above `0x7FFFFFFF` (test262
//! `built-ins/RegExp/quantifier-integer-limit.js`). ECMAScript reads the
//! digits as a mathematical value, so a large bound is legal. XS clamps it
//! to the open-max sentinel; no string the heap budget admits can tell the
//! clamp from the exact bound. Only the `min > max` check needs the exact
//! values, so it compares the digits before clamping.
use ironhorse_regexp::{compile, match_regexp, CompileError};

const SAFE: &str = "9007199254740991";

fn matches(pattern: &str, flags: &str, text: &str) -> bool {
    let program = compile(pattern, flags).unwrap_or_else(|e| panic!("{pattern}: {e:?}"));
    match_regexp(&program, text.as_bytes(), 0).matched
}

#[test]
fn bounds_above_the_sentinel_compile_and_never_overmatch() {
    assert!(!matches(&format!("b{{{SAFE}}}"), "u", ""));
    assert!(!matches(&format!("b{{{SAFE},}}?"), "", "a"));
    assert!(!matches(&format!("b{{{SAFE},{SAFE}}}"), "", "b"));
    for n in [
        "2147483648",
        "4294967295",
        "4294967296",
        "18446744073709551616",
    ] {
        assert!(!matches(&format!("^b{{{n}}}$"), "", "bbbb"));
        assert!(matches(&format!("^b{{0,{n}}}$"), "", "bbbb"));
        assert!(matches(&format!("^b{{3,{n}}}$"), "", "bbbb"));
        assert!(!matches(&format!("^b{{5,{n}}}$"), "", "bbbb"));
    }
}

#[test]
fn bound_order_is_checked_on_the_exact_digits() {
    for (min, max) in [
        ("4294967296", "2147483648"),
        ("18446744073709551617", "18446744073709551616"),
        ("9007199254740992", SAFE),
        ("2147483648", "7"),
    ] {
        let pattern = format!("b{{{min},{max}}}");
        assert!(
            matches!(compile(&pattern, ""), Err(CompileError::Syntax(_))),
            "{pattern} must be a SyntaxError"
        );
    }
    for (min, max) in [
        ("0004294967296", "4294967296"),
        (SAFE, "9007199254740992"),
        ("2147483647", "2147483648"),
    ] {
        let pattern = format!("^b{{{min},{max}}}$");
        assert!(!matches(&pattern, "", "b"), "{pattern} compiles and fails");
    }
}
