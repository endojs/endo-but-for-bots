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
            "var c = new Intl.Collator('de-u-attr-co-phonebk-x-note').resolvedOptions();
             [c.locale, c.collation].join()",
            "de-u-co-phonebk,phonebk",
        ),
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

/// ECMA-402 6.2.1 `IsStructurallyValidLanguageTag`: a tag must be a UTS 35
/// `unicode_locale_id` with no duplicate variant (in the base or a `t`
/// extension's `tlang`) and no duplicate singleton, so BCP 47's
/// grandfathered and extlang forms, private-use-only tags, a `u` key whose
/// second character is a digit, and a malformed `t` extension are all
/// RangeErrors, while valid `t`, other and private-use extensions are not.
#[test]
fn structurally_invalid_language_tags_are_range_errors() {
    let invalid = [
        "",
        "i",
        "x",
        "u",
        "419",
        "u-nu-latn-cu-bob",
        "hans-cmn-cn",
        "cmn-hans-cn-u-u",
        "cmn-hans-cn-t-u-ca-u",
        "de-gregory-gregory",
        "*",
        "de-*",
        "中文",
        "en-ß",
        "ıd",
        "es-Latn-latn",
        "pl-PL-pl",
        "u-ca-gregory",
        "de-1996-1996",
        "pt-u-ca-gregory-u-nu-latn",
        "no-nyn",
        "i-klingon",
        "zh-hak-CN",
        "sgn-ils",
        "x-foo",
        "x-en-US-12345",
        "x-12345-12345-en-US",
        "x-en-US-12345-12345",
        "x-en-u-foo",
        "x-en-u-foo-u-bar",
        "x-u-foo",
        "de_DE",
        "DE_de",
        "cmn_Hans",
        "cmn-hans_cn",
        "es_419",
        "es-419-u-nu-latn-cu_bob",
        "i_klingon",
        "cmn-hans-cn-t-ca-u-ca-x_t-u",
        "enochian_enochian",
        "de-gregory_u-ca-gregory",
        "en\u{0}",
        " en",
        "en ",
        "it-IT-Latn",
        "de-u",
        "de-u-",
        "de-u-ca-",
        "de-u-ca-gregory-",
        "si-x",
        "x-",
        "x-y-",
        "root",
        "abcd",
        "en-t",
        "en-t-a",
        "en-t-x",
        "en-t-0",
        "en-t-",
        "en-t-en-",
        "en-t-0x-",
        "en-t-root",
        "en-t-abcdefghi",
        "en-t-ar-aao",
        "en-t-en-lat0",
        "en-t-en-latn-latn",
        "en-t-en-0",
        "en-t-en-00",
        "en-t-en-0x",
        "en-t-en-x0",
        "en-t-en-latn-0",
        "en-t-en-latn-00",
        "en-t-en-latn-xyz",
        "en-t-en-abcdefghi",
        "en-t-en-latn-gb-ab",
        "en-t-en-latn-gb-abc",
        "en-t-en-latn-gb-abcd",
        "en-t-en-latn-gb-abcdefghi",
        "en-t-d0",
        "en-t-d0-m0",
        "en-t-d0-x-private",
        "en-t-en-gregory-gregory",
        "en-u-c0",
        "en-u-00",
        "en-a",
        "en-a-b",
        "en-x-123456789",
    ];
    let list = invalid
        .iter()
        .map(|tag| format!("{tag:?}"))
        .collect::<Vec<_>>()
        .join(",");
    let source = format!(
        "var bad = []; [{list}].forEach(function (tag) {{ \
         try {{ Intl.getCanonicalLocales(tag); bad.push(tag); }} \
         catch (e) {{ if (!(e instanceof RangeError)) bad.push(tag + ':' + e); }} }}); \
         JSON.stringify(bad)"
    );
    let run = dual_run(&source).expect("the XS oracle machine must start");
    assert_eq!(run.ironhorse_result, "[]", "{:?}", run.ironhorse_halt);
    for (tag, expected) in [
        ("en-u-0c", "en-u-0c"),
        ("EN-latn-us-u-kn-true", "en-Latn-US-u-kn"),
        ("art-lojban", "jbo"),
        ("de-1996", "de-1996"),
        // IsStructurallyValidLanguageTag accepts the input order.
        // CanonicalizeUnicodeLocaleId sorts variants (test262 canonicalized-tags.js).
        ("sl-rozaj-biske-1994", "sl-1994-biske-rozaj"),
    ] {
        let run = dual_run(&format!("Intl.getCanonicalLocales({tag:?})[0]"))
            .expect("the XS oracle machine must start");
        assert_eq!(run.ironhorse_result, expected, "{tag}");
    }
    for tag in [
        "en-t-en-latn-gb",
        "en-t-d0-ascii",
        "en-t-en-d0-ascii-m0-ungegn",
        "de-a-foo-b-bar",
        "en-x-private",
        "en-u-ca-gregory-x-u-nu",
        "en-a-bb-x-1",
        "en-u-attr-ca-gregory",
    ] {
        let run = dual_run(&format!(
            "var r; try {{ Intl.getCanonicalLocales({tag:?}); r = 'ok'; }} catch (e) {{ r = String(e); }} r"
        ))
        .expect("the XS oracle machine must start");
        assert_eq!(run.ironhorse_result, "ok", "{tag}");
    }
}
