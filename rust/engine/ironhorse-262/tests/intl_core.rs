//! Oracle-backed regressions for the deterministic ECMA-402 core profile.

use ironhorse_262::{dual_run, Agreement};

fn ironhorse_result(source: &str, expected: &str) {
    let run = dual_run(source).expect("the XS oracle machine must start");
    assert_eq!(
        run.agreement,
        Agreement::IronhorseOnlyComplete,
        "the pinned XS oracle has no Intl host; Ironhorse must complete `{source}` (halt: {:?})",
        run.ironhorse_halt,
    );
    assert_eq!(
        run.oracle_error, "ReferenceError: get Intl: undefined variable",
        "the host-only exclusion must stay exact",
    );
    assert_eq!(run.ironhorse_result, expected);
}

#[test]
fn canonicalization_and_locale_fields_are_oracle_exact() {
    for (source, expected) in [
        (
            "Intl.getCanonicalLocales('EN-latn-us-u-kn-true-kf-upper')[0]",
            "en-Latn-US-u-kf-upper-kn",
        ),
        (
            "new Intl.Locale('de-latn-de-u-ca-gregory-kn').toString()",
            "de-Latn-DE-u-ca-gregory-kn",
        ),
        ("new Intl.Locale('zh-hans-cn').baseName", "zh-Hans-CN"),
        ("new Intl.Locale('en-u-kn').numeric", "true"),
        ("new Intl.Locale('sr').maximize().toString()", "sr-Cyrl-RS"),
        ("new Intl.Locale('en-Latn-US').minimize().toString()", "en"),
    ] {
        ironhorse_result(source, expected);
    }
}

#[test]
fn collator_options_and_compare_are_oracle_exact() {
    for (source, expected) in [
        ("new Intl.Collator('en').compare('a', 'b') < 0", "true"),
        (
            "new Intl.Collator('en', {numeric:true}).compare('2', '10') < 0",
            "true",
        ),
        (
            "new Intl.Collator('en', {sensitivity:'base'}).compare('A', 'a')",
            "0",
        ),
        ("new Intl.Collator('de').resolvedOptions().locale", "de"),
        (
            "new Intl.Collator('en', {numeric:true}).resolvedOptions().numeric",
            "true",
        ),
    ] {
        ironhorse_result(source, expected);
    }
}

/// ECMA-402 9.2.1 `CanonicalizeLocaleList`: anything but a string or an
/// `Intl.Locale` is `ToObject`'d and read as an array-like, `length` first,
/// then each present index in order, so a throwing `length` or element
/// getter propagates, holes are skipped and a non-string, non-object element
/// is a TypeError.
#[test]
fn canonicalize_locale_list_reads_any_array_like() {
    let probe = |body: &str| {
        format!("var r; try {{ r = JSON.stringify({body}); }} catch (e) {{ r = e.constructor.name + ':' + e.message; }} r")
    };
    for (body, expected) in [
        ("Intl.getCanonicalLocales({0: 'en-us', 1: 'DE', length: 2})", r#"["en-US","de"]"#),
        ("Intl.getCanonicalLocales({0: 'en-US', 1: 'pt-BR', length: '1'})", r#"["en-US"]"#),
        ("Intl.getCanonicalLocales({0: 'en-US', 1: 'pt-BR', length: 1.3})", r#"["en-US"]"#),
        ("Intl.getCanonicalLocales({length: 0})", "[]"),
        ("Intl.getCanonicalLocales({0: 'en-US'})", "[]"),
        ("Intl.getCanonicalLocales(['en-US', , 'en-us'])", r#"["en-US"]"#),
        ("Intl.getCanonicalLocales([new Intl.Locale('fr-ca')])", r#"["fr-CA"]"#),
        ("Intl.getCanonicalLocales(new Intl.Locale('fr-ca'))", r#"["fr-CA"]"#),
        ("Intl.getCanonicalLocales([{toString() { return 'ja-jp'; }}])", r#"["ja-JP"]"#),
        ("Intl.getCanonicalLocales(5)", "[]"),
        (
            "Intl.getCanonicalLocales(Object.defineProperty({0: 'en-US', length: 2}, '1', {get() { throw new SyntaxError('element'); }}))",
            "SyntaxError:element",
        ),
        (
            "Intl.getCanonicalLocales(Object.defineProperty({0: 'en-US'}, 'length', {get() { throw new SyntaxError('length'); }}))",
            "SyntaxError:length",
        ),
        (
            "Intl.getCanonicalLocales(new Proxy({0: 'en-US', length: 1}, {has(t, k) { throw new SyntaxError('has ' + String(k)); }}))",
            "SyntaxError:has 0",
        ),
        ("Intl.getCanonicalLocales([5])", "TypeError"),
        ("Intl.getCanonicalLocales(null)", "TypeError"),
    ] {
        let run = dual_run(&probe(body)).expect("the XS oracle machine must start");
        let result = run.ironhorse_result;
        if expected == "TypeError" {
            assert!(result.starts_with("TypeError:"), "{body}: {result}");
        } else {
            assert_eq!(result, expected, "{body}");
        }
    }
}
