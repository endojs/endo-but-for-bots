//! `Intl.NumberFormat.prototype.formatRange` and `formatRangeToParts`:
//! formatted where the frozen locale profile has range data (English and
//! European Portuguese), refused by name where it does not.
//!
//! The renderings are the ones ICU-based engines give, which test262's
//! `formatRange/en-US.js` and `formatRangeToParts/en-US.js` record: XS ships
//! no `Intl`, so no oracle checks them.

use ironhorse_vm::{parse_symbols, Interp};

fn evaluate(source: &str) -> String {
    let (code, symbols) = ironhorse_compile::compile_atoms(source).unwrap();
    let mut vm = Interp::new();
    vm.link_intrinsics(&parse_symbols(&symbols));
    let outcome = vm.run(&code);
    assert!(outcome.completed, "{source}: {:?}", outcome.halt);
    outcome.result
}

#[test]
fn format_range_renders_and_collapses() {
    assert_eq!(
        evaluate("new Intl.NumberFormat('en').formatRange(1, 5)"),
        "1–5"
    );
    assert_eq!(
        evaluate(
            "new Intl.NumberFormat('en-US', {style:'currency', currency:'USD', \
             maximumFractionDigits:0}).formatRange(3, 5)"
        ),
        "$3 – $5"
    );
    assert_eq!(
        evaluate("new Intl.NumberFormat('en').formatRange(23n, 12n)"),
        "23–12"
    );
    assert_eq!(
        evaluate("new Intl.NumberFormat('en').formatRange(1, 1)"),
        "~1"
    );
}

#[test]
fn format_range_to_parts_carries_sources() {
    assert_eq!(
        evaluate(
            "new Intl.NumberFormat('en').formatRangeToParts(1, 5)\
             .map(p => p.type + ':' + p.value + ':' + p.source).join('|')"
        ),
        "integer:1:startRange|literal:–:shared|integer:5:endRange"
    );
}

/// An undefined end is a TypeError before either end is converted; a NaN
/// end is a RangeError after both are.
#[test]
fn errors_come_in_spec_order() {
    let probe = |args: &str| {
        evaluate(&format!(
            "(function () {{ let log = []; \
             const v = n => ({{ valueOf() {{ log.push(n); return n; }} }}); \
             try {{ new Intl.NumberFormat('en').formatRange({args}); return 'none'; }} \
             catch (e) {{ return e.constructor.name + ':' + log.join(','); }} }})()"
        ))
    };
    assert_eq!(probe("v(1), undefined"), "TypeError:");
    assert_eq!(probe("v(1)"), "TypeError:");
    assert_eq!(probe("NaN, v(2)"), "RangeError:2");
    assert_eq!(probe("v(1), Symbol()"), "TypeError:1");
}

/// A locale whose range data the profile does not model takes the named
/// skip rather than borrowing English's separator.
#[test]
fn an_unmodeled_locale_takes_the_named_skip() {
    for locale in ["de", "ja", "pt-BR"] {
        let source = format!("new Intl.NumberFormat('{locale}').formatRange(1, 5)");
        let (code, symbols) = ironhorse_compile::compile_atoms(&source).unwrap();
        let mut vm = Interp::new();
        vm.link_intrinsics(&parse_symbols(&symbols));
        let outcome = vm.run(&code);
        assert!(!outcome.completed, "{locale}: {:?}", outcome.result);
        assert!(
            matches!(
                &outcome.halt,
                ironhorse_vm::Halt::NotImplemented(label)
                    if *label == "Intl.NumberFormat:formatRange"
            ),
            "{locale}: {:?}",
            outcome.halt
        );
    }
}
