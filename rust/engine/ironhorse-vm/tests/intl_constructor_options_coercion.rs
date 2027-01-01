//! `Intl.Collator`, `Intl.NumberFormat`, `Intl.PluralRules` and
//! `Intl.DateTimeFormat` coerce their options with ECMA-402
//! CoerceOptionsToObject, as do `String.prototype.localeCompare` and
//! `Number.prototype.toLocaleString` through them: `undefined` reads
//! nothing, `null` throws a TypeError and a primitive is read through its
//! wrapper, so an `Object.prototype` getter sees one `localeMatcher` read.
//! `Intl.ListFormat` and `Intl.Segmenter` take GetOptionsObject and still
//! refuse a primitive. `Date.prototype.toLocaleString` does not reach
//! `Intl.DateTimeFormat` yet and is not covered here. Expected values follow
//! test262 `intl402/{NumberFormat,DateTimeFormat}/constructor-options-toobject.js`;
//! the pinned XS build has no Intl to compare with.
use ironhorse_vm::{parse_symbols, Interp};

const COERCING: [&str; 6] = [
    "new Intl.Collator('en', OPTIONS)",
    "new Intl.NumberFormat('en', OPTIONS)",
    "new Intl.PluralRules('en', OPTIONS)",
    "new Intl.DateTimeFormat('en', OPTIONS)",
    "'a'.localeCompare('b', 'en', OPTIONS)",
    "(1).toLocaleString('en', OPTIONS)",
];

fn run(source: &str) -> String {
    let mut vm = Interp::new();
    let (code, symbols) = ironhorse_compile::compile_atoms(source).unwrap();
    let code = vm.relink_crank(&code, &parse_symbols(&symbols)).unwrap();
    let out = vm.run(&code);
    assert!(out.completed, "{source}: {:?}", out.halt);
    out.result
}

fn outcomes(expression: &str) -> String {
    let call = expression.replace("OPTIONS", "o");
    run(&format!(
        "var called = 0;
         Object.defineProperty(Object.prototype, 'localeMatcher', {{
           get() {{ ++called; return 'best fit'; }}, configurable: true
         }});
         [undefined, null, true, 'foo', 42, Symbol()].map(function (o) {{
           called = 0;
           try {{ {call}; return 'ok:' + called; }}
           catch (e) {{ return e.constructor.name + ':' + called; }}
         }}).join()"
    ))
}

#[test]
fn coercing_constructors_read_primitive_options_through_a_wrapper() {
    for expression in COERCING {
        assert_eq!(
            outcomes(expression),
            "ok:0,TypeError:0,ok:1,ok:1,ok:1,ok:1",
            "{expression}"
        );
    }
}

#[test]
fn get_options_object_constructors_still_refuse_primitives() {
    for name in ["ListFormat", "Segmenter"] {
        assert_eq!(
            outcomes(&format!("new Intl.{name}('en', OPTIONS)")),
            "ok:0,TypeError:0,TypeError:0,TypeError:0,TypeError:0,TypeError:0",
            "{name}"
        );
    }
}

#[test]
fn a_wrapped_primitive_reads_like_its_wrapper_object() {
    let shape = run(
        "var a = new Intl.NumberFormat(['en-US'], 'foo').resolvedOptions();
         var b = new Intl.NumberFormat(['en-US'], new String('foo')).resolvedOptions();
         var c = new Intl.DateTimeFormat(['en-US'], 42).resolvedOptions();
         var d = new Intl.DateTimeFormat(['en-US'], new Number(42)).resolvedOptions();
         [a.locale === b.locale, a.style === b.style, a.useGrouping === b.useGrouping,
          c.locale === d.locale, c.calendar === d.calendar, c.year === d.year,
          c.timeZone === d.timeZone].join()",
    );
    assert_eq!(shape, "true,true,true,true,true,true,true");
}
