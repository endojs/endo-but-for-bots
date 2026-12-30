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
