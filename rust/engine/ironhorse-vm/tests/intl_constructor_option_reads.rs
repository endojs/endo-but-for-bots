//! Intl.Collator (and `localeCompare`, which creates one) reads its options
//! in InitializeCollator's order, `localeMatcher` included, and
//! Intl.PluralRules reads `compactDisplay` after `notation`. Expected orders
//! follow ECMA-402 and test262 `intl402/Collator/constructor-options-throwing-getters.js`,
//! `intl402/PluralRules/constructor-options-throwing-getters.js` and
//! `intl402/String/prototype/localeCompare/throws-same-exceptions-as-Collator.js`;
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

/// The option names `construct` reads from a logging options object.
fn reads(construct: &str) -> String {
    run(&format!(
        "var log = []; var options = new Proxy({{}}, {{ get(t, k) {{ log.push(String(k)); }} }}); \
         {construct}; log.join()"
    ))
}

#[test]
fn collator_reads_its_options_in_specification_order() {
    let order = "usage,localeMatcher,collation,numeric,caseFirst,sensitivity,ignorePunctuation";
    assert_eq!(reads("new Intl.Collator('en', options)"), order);
    assert_eq!(reads("''.localeCompare('', 'en', options)"), order);
}

#[test]
fn plural_rules_reads_compact_display_after_notation() {
    assert_eq!(
        reads("new Intl.PluralRules('en', options)"),
        "localeMatcher,type,notation,compactDisplay,minimumIntegerDigits,\
         minimumFractionDigits,maximumFractionDigits,minimumSignificantDigits,\
         maximumSignificantDigits,roundingIncrement,roundingMode,roundingPriority,\
         trailingZeroDisplay"
    );
}

#[test]
fn an_invalid_locale_matcher_or_compact_display_is_a_range_error() {
    for call in [
        "new Intl.Collator([], { localeMatcher: null })",
        "''.localeCompare('', [], { localeMatcher: 'fastest' })",
        "new Intl.PluralRules([], { compactDisplay: 'medium' })",
    ] {
        assert_eq!(
            run(&format!(
                "(function () {{ try {{ {call}; return 'none'; }} catch (e) {{ return e.constructor.name; }} }})()"
            )),
            "RangeError",
            "{call}"
        );
    }
    assert_eq!(
        run("new Intl.Collator('en', { localeMatcher: 'lookup', usage: 'search' }).resolvedOptions().usage"),
        "search"
    );
}

#[test]
fn locale_reads_the_language_id_before_the_extension_options() {
    assert_eq!(
        reads("new Intl.Locale('en', options)"),
        "language,script,region,variants,calendar,collation,firstDayOfWeek,hourCycle,caseFirst,numeric,numberingSystem"
    );
}

#[test]
fn locale_replaces_the_variant_sequence_and_maps_weekdays() {
    assert_eq!(
        run("new Intl.Locale('en-fonipa-u-fw-fri', { variants: 'Rozaj-1994', firstDayOfWeek: 0 }).toString()"),
        "en-1994-rozaj-u-fw-sun"
    );
    assert_eq!(
        run("new Intl.Locale('de', { firstDayOfWeek: 'abc-def' }).firstDayOfWeek"),
        "abc-def"
    );
}

#[test]
fn locale_rejects_malformed_overrides_before_reading_later_options() {
    for option in [
        "language: 'root'",
        "variants: '1996-1996'",
        "variants: 'Latn'",
        "hourCycle: 'H12'",
        "caseFirst: 'Upper'",
    ] {
        let source = format!(
            "try {{ new Intl.Locale('en', {{ {option}, get numeric() {{ throw 'late'; }} }}); 'ok' }}
             catch (e) {{ e.name }}"
        );
        assert_eq!(run(&source), "RangeError", "{option}");
    }
}

#[test]
fn locale_rejects_null_options_before_validating_the_tag() {
    assert_eq!(
        run("try { new Intl.Locale('bad_tag', null); } catch (e) { e.name }"),
        "TypeError"
    );
}
