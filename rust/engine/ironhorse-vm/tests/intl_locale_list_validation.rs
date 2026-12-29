//! Every locale-taking operation reads its `locales` argument with ECMA-402
//! `CanonicalizeLocaleList`, not only its first element: an invalid tag later
//! in the list is a RangeError, a non-string non-object element a TypeError,
//! and `null` a TypeError from `ToObject`. Expected values follow test262
//! `intl402/String/prototype/{toLocaleLowerCase,toLocaleUpperCase}/validates-all-locale-identifiers.js`
//! and `intl402/String/prototype/localeCompare/throws-same-exceptions-as-Collator.js`;
//! the pinned XS build has no Intl to compare with.
use ironhorse_vm::{parse_symbols, Interp};

fn run(source: &str) -> String {
    let mut vm = Interp::new();
    let (code, symbols) = ironhorse_compile::compile_atoms(source).unwrap();
    let code = vm.relink_crank(&code, &parse_symbols(&symbols)).unwrap();
    let out = vm.run(&code);
    assert!(out.completed, "{source}: {:?}", out.halt);
    out.result
}

/// The constructor name of what `call` throws, or `none`.
fn thrown(call: &str) -> String {
    run(&format!(
        "(function () {{ try {{ {call}; return 'none'; }} catch (e) {{ return e.constructor.name; }} }})()"
    ))
}

#[test]
fn an_invalid_tag_after_the_first_is_a_range_error() {
    for call in [
        "''.toLocaleLowerCase(['en-US', 'this is not a valid locale'])",
        "''.toLocaleUpperCase(['en-US', 'this is not a valid locale'])",
        "''.localeCompare('', ['en-US', 'i'])",
        "new Intl.Collator(['en', 'de_DE'])",
        "new Intl.PluralRules(['en', 'i'])",
    ] {
        assert_eq!(thrown(call), "RangeError", "{call}");
    }
}

#[test]
fn null_and_non_string_elements_are_type_errors() {
    for call in [
        "''.toLocaleLowerCase(null)",
        "''.localeCompare('', null)",
        "''.localeCompare('', [NaN])",
        "''.toLocaleUpperCase(['en', 1])",
        "new Intl.Collator(null)",
    ] {
        assert_eq!(thrown(call), "TypeError", "{call}");
    }
}

#[test]
fn the_first_valid_tag_still_selects_the_locale() {
    assert_eq!(run("'I'.toLocaleLowerCase(['tr', 'en'])"), "\u{131}");
    assert_eq!(run("'I'.toLocaleLowerCase(['en', 'tr'])"), "i");
    assert_eq!(run("'I'.toLocaleLowerCase([])"), "i");
    assert_eq!(
        run("'I'.toLocaleLowerCase(new Intl.Locale('az'))"),
        "\u{131}"
    );
}
