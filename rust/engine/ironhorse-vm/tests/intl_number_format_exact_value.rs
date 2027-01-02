//! ECMA-402 `ToIntlMathematicalValue`: `Intl.NumberFormat.prototype.format`
//! and `formatToParts` keep the exact decimal value of a numeric string and of
//! a BigInt instead of narrowing it to the nearest double first. `"1.15"` is a
//! tie at two significant digits, so `halfEven` rounds it up, while the double
//! `1.15` lies below the tie and rounds down. Expected values follow test262
//! `intl402/NumberFormat/prototype/format/{format-rounding-mode-half-even,
//! format-rounding-increment-5,value-decimal-string,
//! format-fraction-digits-precision}.js`; the pinned XS build has no Intl to
//! compare with.
use ironhorse_vm::{parse_symbols, Interp};

fn run(source: &str) -> String {
    let mut vm = Interp::new();
    let (code, symbols) = ironhorse_compile::compile_atoms(source).unwrap();
    let code = vm.relink_crank(&code, &parse_symbols(&symbols)).unwrap();
    let out = vm.run(&code);
    assert!(out.completed, "{source}: {:?}", out.halt);
    out.result
}

fn format(options: &str, value: &str) -> String {
    run(&format!(
        "new Intl.NumberFormat('en', {options}).format({value})"
    ))
}

#[test]
fn a_numeric_string_rounds_at_its_exact_value() {
    let half_even = "{useGrouping: false, roundingMode: 'halfEven', maximumSignificantDigits: 2}";
    assert_eq!(format(half_even, "'1.15'"), "1.2");
    assert_eq!(format(half_even, "'1.25'"), "1.2");
    assert_eq!(format(half_even, "'-1.15'"), "-1.2");
    // The double nearest 1.15 is below the tie: the Number path is unchanged.
    assert_eq!(format(half_even, "1.15"), "1.1");

    let increment = "{roundingIncrement: 5, maximumFractionDigits: 2, minimumFractionDigits: 2}";
    assert_eq!(format(increment, "'1.0750'"), "1.10");
    assert_eq!(format(increment, "'1.0625'"), "1.05");

    let wide = "{maximumFractionDigits: 20}";
    assert_eq!(format(wide, "'1.0000000000000001'"), "1.0000000000000001");
    assert_eq!(
        format(
            "{useGrouping: false}",
            "'12344501000000000000000000000000000'"
        ),
        "12344501000000000000000000000000000"
    );
}

#[test]
fn the_string_grammar_is_string_numeric_literal() {
    let plain = "{}";
    assert_eq!(format(plain, "' \\n42\\t'"), "42");
    assert_eq!(format(plain, "'-0'"), "-0");
    assert_eq!(format(plain, "'+.5e1'"), "5");
    assert_eq!(format(plain, "'.5'"), "0.5");
    assert_eq!(format(plain, "'5.'"), "5");
    assert_eq!(format(plain, "'0x1F'"), "31");
    assert_eq!(format(plain, "'0b101'"), "5");
    assert_eq!(format(plain, "'0o17'"), "15");
    assert_eq!(
        format("{useGrouping: false}", "'0x100000000000000001'"),
        "295147905179352825857"
    );
    // Not finite literals: ToNumber's value.
    assert_eq!(format(plain, "''"), "0");
    assert_eq!(format(plain, "'-Infinity'"), "-∞");
    // An exact value is rendered up to a leading digit at 10^400; past that
    // bound (a resource limit, not the specification's) the string takes the
    // Number path.
    assert_eq!(
        run("new Intl.NumberFormat('en', {useGrouping: false}).format('1e400').length"),
        "401"
    );
    assert_eq!(format(plain, "'1e401'"), "∞");
    assert_eq!(format(plain, "'1e-401'"), "0");
    assert_eq!(format(plain, "'1_000'"), "NaN");
    assert_eq!(format(plain, "'-0x10'"), "NaN");
    assert_eq!(format(plain, "'1e'"), "NaN");
}

#[test]
fn a_bigint_and_an_object_convert_through_to_primitive() {
    assert_eq!(
        format("{}", "12345678901234567890n"),
        "12,345,678,901,234,567,890"
    );
    assert_eq!(format("{}", "-5n"), "-5");
    // ToPrimitive with hint Number reaches valueOf, whose string is exact.
    assert_eq!(
        format(
            "{roundingMode: 'halfEven', maximumSignificantDigits: 2}",
            "{valueOf() { return '1.15'; }}"
        ),
        "1.2"
    );
}

#[test]
fn format_to_parts_and_the_bound_format_agree() {
    assert_eq!(
        run(
            "new Intl.NumberFormat('en', {maximumSignificantDigits: 2, roundingMode: 'halfEven'})
               .formatToParts('1.15').map(p => p.type + ':' + p.value).join()"
        ),
        "integer:1,decimal:.,fraction:2"
    );
    assert_eq!(
        run("var f = new Intl.NumberFormat('en', {maximumSignificantDigits: 2, roundingMode: 'halfEven'}).format;
             f('1.15')"),
        "1.2"
    );
}

// A numeric string of 128 or more code units built by `+` is a rope; it
// keeps its exact value rather than falling back to its Number.
#[test]
fn a_rope_numeric_string_keeps_its_exact_value() {
    let result = run("var s = '1';
         for (var i = 0; i < 128; i++) s += '0';
         s += '1';
         new Intl.NumberFormat('en', {useGrouping: false}).format(s)");
    assert_eq!(result, format!("1{}1", "0".repeat(128)));
}
