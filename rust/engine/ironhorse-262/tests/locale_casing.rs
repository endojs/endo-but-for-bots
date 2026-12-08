//! `toLocaleLowerCase` and `toLocaleUpperCase` apply the Turkish, Azeri and
//! Lithuanian contexts of Unicode `SpecialCasing.txt` across intervening
//! combining marks. Each script completes with the hex code units of its
//! result.

fn assert_ironhorse_result(source: &str, expected: &str) {
    let (bytecode, symbols) = ironhorse_compile::compile_atoms(source).expect("source compiles");
    let run = ironhorse_vm::run_program_with_symbols(&bytecode, &symbols);
    assert!(
        run.completed,
        "IronHorse completes {source:?}: {:?}",
        run.halt
    );
    assert_eq!(run.result, expected);
}

fn assert_units(expression: &str, expected: &str) {
    assert_ironhorse_result(
        &format!(
            "var s = {expression}; var units = []; \
             for (var i = 0; i < s.length; i++) units.push(s.charCodeAt(i).toString(16)); \
             units.join(' ')"
        ),
        expected,
    );
}

#[test]
fn turkish_lowercase_looks_past_a_class_220_mark_for_the_dot() {
    assert_units(r#""Ị̇".toLocaleLowerCase("tr")"#, "69 323");
    assert_units(r#""Ị̇".toLocaleLowerCase("az")"#, "69 323");
    // A class 230 mark ends the scan: the I stays dotless.
    assert_units(r#""Ì̇".toLocaleLowerCase("tr")"#, "131 300 307");
    assert_units(r#""İ".toLocaleLowerCase("tr")"#, "69");
    assert_units(r#""İ".toLocaleLowerCase("tr")"#, "69");
    assert_units(r#""i".toLocaleUpperCase("az")"#, "130");
}

#[test]
fn lithuanian_lowercase_keeps_the_dot_under_more_accents_above() {
    assert_units(r#""Ì".toLocaleLowerCase("lt")"#, "69 307 300");
    assert_units(r#""J̥̀".toLocaleLowerCase("lt")"#, "6a 307 325 300");
    assert_units(r#""Į̀".toLocaleLowerCase("lt")"#, "12f 307 300");
    assert_units(r#""Ì".toLocaleLowerCase("lt")"#, "69 307 300");
}

#[test]
fn lithuanian_uppercase_drops_the_dot_after_a_soft_dotted_letter() {
    assert_units(r#""i̇".toLocaleUpperCase("lt")"#, "49");
    assert_units(r#""ị̇".toLocaleUpperCase("lt")"#, "49 323");
    assert_units(r#""İ".toLocaleUpperCase("lt")"#, "49 307");
}

#[test]
fn other_locales_keep_default_casing() {
    assert_units(r#""İ".toLocaleLowerCase("en")"#, "69 307");
    assert_units(r#""İ".toLowerCase()"#, "69 307");
    assert_units(r#""Ì".toLocaleLowerCase("en")"#, "69 300");
}
