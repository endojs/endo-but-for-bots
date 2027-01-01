//! `String.prototype.toLocaleLowerCase` and `toLocaleUpperCase` apply the
//! conditional, language-sensitive mappings of Unicode `SpecialCasing.txt`
//! (ECMA-402 TransformCase) with their casing contexts (Unicode 3.13,
//! table 3-17): Turkish and Azeri `After_I` and `Not_Before_Dot`, and
//! Lithuanian `More_Above` and `After_Soft_Dotted`, where only a character
//! of combining class 0 or 230 (Above) breaks the context. Expected values
//! follow test262 `intl402/String/prototype/toLocaleLowerCase/special_casing_*.js`
//! and `toLocaleUpperCase/special_casing_Lithuanian.js`; the pinned XS build
//! applies only its default locale, so there is no oracle to compare with.
use ironhorse_vm::{parse_symbols, Interp};

/// Run `expr` and return its result as comma-separated hexadecimal code units.
fn units(expr: &str) -> String {
    let mut vm = Interp::new();
    let source = format!(
        "var s = {expr}; var out = []; \
         for (var i = 0; i < s.length; i++) out.push(s.charCodeAt(i).toString(16)); \
         out.join(',')"
    );
    let (code, symbols) = ironhorse_compile::compile_atoms(&source).unwrap();
    let code = vm.relink_crank(&code, &parse_symbols(&symbols)).unwrap();
    let out = vm.run(&code);
    assert!(out.completed, "{expr}: {:?}", out.halt);
    out.result
}

fn check(cases: &[(&str, &str)]) {
    for (expr, expected) in cases {
        assert_eq!(units(expr), *expected, "{expr}");
    }
}

#[test]
fn turkish_and_azeri_lowercase_dotted_and_dotless_i_in_context() {
    for language in ["tr", "az", "tr-TR", "az-Latn"] {
        let lower = |s: &str| format!("{s}.toLocaleLowerCase('{language}')");
        check(&[
            (&lower("'\\u0130'"), "69"),
            (&lower("'I\\u0307'"), "69"),
            (&lower("'I\\u0323\\u0307'"), "69,323"),
            (&lower("'I\\uD800\\uDDFD\\u0307'"), "69,d800,ddfd"),
            (&lower("'IA\\u0307'"), "131,61,307"),
            (&lower("'I\\u0300\\u0307'"), "131,300,307"),
            (&lower("'I\\uD834\\uDD85\\u0307'"), "131,d834,dd85,307"),
            (&lower("'I'"), "131"),
            (&lower("'i\\u0131'"), "69,131"),
            (&lower("'a\\u0307'"), "61,307"),
        ]);
    }
}

#[test]
fn turkish_uppercase_dotted_i_is_unconditional() {
    check(&[
        ("'i\\u0131'.toLocaleUpperCase('tr')", "130,49"),
        ("'i\\u0307'.toLocaleUpperCase('az')", "130,307"),
    ]);
}

#[test]
fn lithuanian_lowercase_keeps_the_dot_before_an_accent_above() {
    check(&[
        ("'I\\u0300'.toLocaleLowerCase('lt')", "69,307,300"),
        ("'J\\u0300'.toLocaleLowerCase('lt')", "6a,307,300"),
        ("'\\u012E\\u0300'.toLocaleLowerCase('lt')", "12f,307,300"),
        (
            "'I\\uD834\\uDD85'.toLocaleLowerCase('lt')",
            "69,307,d834,dd85",
        ),
        (
            "'J\\u0325\\u0300'.toLocaleLowerCase('lt')",
            "6a,307,325,300",
        ),
        (
            "'\\u012E\\uD800\\uDDFD\\uD834\\uDD85'.toLocaleLowerCase('lt')",
            "12f,307,d800,ddfd,d834,dd85",
        ),
        ("'IA\\u0300'.toLocaleLowerCase('lt')", "69,61,300"),
        ("'I'.toLocaleLowerCase('lt-LT')", "69"),
        ("'\\u00CC'.toLocaleLowerCase('lt')", "69,307,300"),
        ("'\\u00CD'.toLocaleLowerCase('lt')", "69,307,301"),
        ("'\\u0128'.toLocaleLowerCase('lt')", "69,307,303"),
        ("'\\u00CC'.toLocaleLowerCase('en')", "ec"),
    ]);
}

#[test]
fn lithuanian_uppercase_drops_the_dot_after_a_soft_dotted_letter() {
    check(&[
        ("'I\\u0307'.toLocaleUpperCase('lt')", "49,307"),
        ("'J\\u0307'.toLocaleUpperCase('lt')", "4a,307"),
        ("'i\\u0307'.toLocaleUpperCase('lt')", "49"),
        ("'j\\u0323\\u0307'.toLocaleUpperCase('lt')", "4a,323"),
        (
            "'\\u0456\\uD800\\uDDFD\\u0307'.toLocaleUpperCase('lt')",
            "406,d800,ddfd",
        ),
        (
            "'\\uD835\\uDC22\\u0307'.toLocaleUpperCase('lt')",
            "d835,dc22",
        ),
        ("'i\\u0300\\u0307'.toLocaleUpperCase('lt')", "49,300,307"),
        ("'ia\\u0307'.toLocaleUpperCase('lt')", "49,41,307"),
        ("'i\\u0307'.toLocaleUpperCase('en')", "49,307"),
    ]);
}
