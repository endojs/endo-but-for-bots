//! Every Intl constructor's `supportedLocalesOf(locales, options)` runs
//! ECMA-402 9.2.10 SupportedLocales: after the locale list it coerces the
//! options with CoerceOptionsToObject (`undefined` reads nothing, `null`
//! throws a TypeError, a primitive reads through its wrapper) and reads
//! `localeMatcher` once, a RangeError for anything but `"lookup"` or
//! `"best fit"`. Expected values follow test262
//! `intl402/{ListFormat,Segmenter}/constructor/supportedLocalesOf/options-*.js`
//! and `intl402/supportedLocalesOf-test-option-localeMatcher.js`; the pinned
//! XS build has no Intl to compare with.
use ironhorse_vm::{parse_symbols, Interp};

const CONSTRUCTORS: [&str; 7] = [
    "Locale",
    "Collator",
    "ListFormat",
    "PluralRules",
    "Segmenter",
    "DateTimeFormat",
    "NumberFormat",
];

fn run(source: &str) -> String {
    let mut vm = Interp::new();
    let (code, symbols) = ironhorse_compile::compile_atoms(source).unwrap();
    let code = vm.relink_crank(&code, &parse_symbols(&symbols)).unwrap();
    let out = vm.run(&code);
    assert!(out.completed, "{source}: {:?}", out.halt);
    out.result
}

#[test]
fn null_options_are_a_type_error() {
    for name in CONSTRUCTORS {
        let thrown = run(&format!(
            "try {{ Intl.{name}.supportedLocalesOf([], null); 'none' }}
             catch (e) {{ e.constructor.name }}"
        ));
        assert_eq!(thrown, "TypeError", "{name}");
    }
}

#[test]
fn primitive_options_read_the_matcher_through_their_wrapper() {
    for name in CONSTRUCTORS {
        let calls = run(&format!(
            "var called = 0;
             Object.defineProperty(Object.prototype, 'localeMatcher', {{
               get() {{ ++called; return 'best fit'; }}, configurable: true
             }});
             var counts = [true, 'test', 7, Symbol()].map(function (o) {{
               called = 0;
               var r = Intl.{name}.supportedLocalesOf([], o);
               return Array.isArray(r) + ':' + called;
             }});
             called = 0;
             Intl.{name}.supportedLocalesOf([]);
             counts.push('undefined:' + called);
             counts.join()"
        ));
        assert_eq!(calls, "true:1,true:1,true:1,true:1,undefined:0", "{name}");
    }
}

#[test]
fn an_unknown_matcher_is_a_range_error() {
    for name in CONSTRUCTORS {
        let results = run(&format!(
            "[undefined, 'lookup', 'best fit', {{ toString() {{ return 'lookup'; }} }},
              null, 0, true, 'Lookup', 'best\\u00a0fit', 'lookup\\0'].map(function (m) {{
               try {{ return Intl.{name}.supportedLocalesOf(['en'], {{ localeMatcher: m }}).join('|'); }}
               catch (e) {{ return e.constructor.name; }}
             }}).join()"
        ));
        assert_eq!(
            results,
            "en,en,en,en,RangeError,RangeError,RangeError,RangeError,RangeError,RangeError",
            "{name}"
        );
    }
}

#[test]
fn the_locale_list_is_read_before_the_options() {
    for name in CONSTRUCTORS {
        let thrown = run(&format!(
            "try {{ Intl.{name}.supportedLocalesOf(['not a tag'], null); 'none' }}
             catch (e) {{ e.constructor.name }}"
        ));
        assert_eq!(thrown, "RangeError", "{name}");
    }
}
