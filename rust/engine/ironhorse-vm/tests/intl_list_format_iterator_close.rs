//! ECMA-402 StringListFromIterable closes the iterator when an element is
//! not a String: `Intl.ListFormat.prototype.format` and `formatToParts`
//! call the iterator's `return` (IteratorClose with a throw completion), and
//! the TypeError still wins over anything `return` throws. An abrupt `next`
//! does not close. Expected values follow test262
//! `intl402/ListFormat/prototype/{format,formatToParts}/iterable-iteratorclose.js`;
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

fn closes(method: &str, return_body: &str, next_body: &str) -> String {
    run(&format!(
        "var lf = new Intl.ListFormat();
         var it = {{
           count: 0, closed: 0,
           [Symbol.iterator]() {{ return this; }},
           return() {{ this.closed++; {return_body} }},
           next() {{ {next_body} }}
         }};
         var outcome;
         try {{ lf.{method}(it); outcome = 'ok'; }}
         catch (e) {{ outcome = e.constructor.name; }}
         [outcome, it.count, it.closed].join()"
    ))
}

const YIELD_A_NUMBER_THIRD: &str = "this.count++;
    if (this.count == 3) return {done: false, value: 3};
    if (this.count < 5) return {done: false, value: String(this.count)};
    return {done: true};";

#[test]
fn a_non_string_element_closes_the_iterator() {
    for method in ["format", "formatToParts"] {
        assert_eq!(
            closes(method, "return {};", YIELD_A_NUMBER_THIRD),
            "TypeError,3,1",
            "{method}"
        );
    }
}

#[test]
fn the_type_error_wins_over_a_throwing_return() {
    for method in ["format", "formatToParts"] {
        assert_eq!(
            closes(
                method,
                "throw new RangeError('from return');",
                YIELD_A_NUMBER_THIRD
            ),
            "TypeError,3,1",
            "{method}"
        );
    }
}

#[test]
fn an_abrupt_next_and_a_complete_list_do_not_close() {
    assert_eq!(
        closes(
            "format",
            "",
            "this.count++; throw new SyntaxError('from next');"
        ),
        "SyntaxError,1,0"
    );
    assert_eq!(
        closes(
            "format",
            "",
            "this.count++; return this.count < 3 ? {done: false, value: 'x'} : {done: true};"
        ),
        "ok,3,0"
    );
}

// A string of 128 or more code units built by `+` is a rope; it is still a
// String element, not a reason to close the iterator.
#[test]
fn a_rope_string_element_is_a_string() {
    for method in ["format", "formatToParts"] {
        let result = run(&format!(
            "var s = '';
             for (var i = 0; i < 200; i++) s += 'a';
             var items = [s, 'b'], n = 0;
             var it = {{
               [Symbol.iterator]() {{ return this; }},
               next() {{ return n < 2 ? {{done: false, value: items[n++]}} : {{done: true}}; }}
             }};
             var r = new Intl.ListFormat('en').{method}(it);
             var text = typeof r == 'string' ? r : r.map(p => p.value).join('');
             [text.length, text.slice(0, 200) === s, text.slice(-1)].join()"
        ));
        assert_eq!(result, "206,true,b", "{method}");
    }
}
