//! These programs take arms of the named natives that no other test takes.

use ironhorse_262::{dual_run, Agreement};

fn pins(source: &str, expected: &str) {
    let run = dual_run(source).expect("the pinned XS oracle must start");
    assert_eq!(
        run.agreement,
        Agreement::BothComplete,
        "`{source}` must complete on both engines (halt: {:?})",
        run.ironhorse_halt,
    );
    assert!(
        run.result_agrees,
        "`{source}` diverged: oracle={:?} ironhorse={:?}",
        run.oracle_result, run.ironhorse_result,
    );
    assert_eq!(run.ironhorse_result, expected, "for `{source}`");
}

#[test]
fn json_parse_reviver_sees_source_text_of_keyword_literals() {
    pins(
        "JSON.parse('[true,false,null,1]', function(k,v,c){ return typeof v === 'object' ? v : (c && c.source) })",
        "true,false,,1",
    );
    pins(
        r#"JSON.parse('{"a":true,"b":null,"c":false}', function(k,v,c){ return k===''?v:(c&&c.source) }).a"#,
        "true",
    );
}

#[test]
fn json_parse_decodes_short_escapes_in_code_unit_strings() {
    pins(
        r#"JSON.parse('"x\\"y\\\\z\\/w\\b\\f\\n\\r\\t\\u0041"').split('').map(function(c){ return c.charCodeAt(0) }).join()"#,
        "120,34,121,92,122,47,119,8,12,10,13,9,65",
    );
    pins(
        r#"JSON.parse('"\\b\\f\\/\\\\"', function(k,v,c){ return c.source })"#,
        r#""\b\f\/\\""#,
    );
}

#[test]
fn typed_array_slice_into_species_view_over_the_source_buffer() {
    pins(
        "var a=new Uint8Array([1,2,3,4,5,6]); a.constructor={}; a.constructor[Symbol.species]=function(n){ return new Uint8Array(a.buffer, 1, n) }; a.slice(0,4).join()+'|'+a.join()",
        "1,1,1,1|1,1,1,1,1,6",
    );
    pins(
        "var a=new Uint8Array([1,2,3,4,5,6]); a.constructor={}; a.constructor[Symbol.species]=function(n){ return new Uint8Array(a.buffer, 0, n) }; a.slice(2,6).join()+'|'+a.join()",
        "3,4,5,6|3,4,5,6,5,6",
    );
}

#[test]
fn typed_array_from_looks_up_the_iterator_of_primitive_sources() {
    pins(
        "var r=[]; for (var v of [5, true, 1n, Symbol()]) { try { Uint8Array.from(v); r.push('ok'); } catch (e) { r.push(e.constructor.name); } } r.join()+'|'+Uint8Array.from('12').join()",
        "ok,ok,ok,ok|1,2",
    );
    pins(
        "var r=[]; for (var v of [5, true, 1n, Symbol()]) { Object.getPrototypeOf(v)[Symbol.iterator]=function*(){ yield 2; yield 3 }; r.push(Uint8Array.from(v).join(':')); } r.join()",
        "2:3,2:3,2:3,2:3",
    );
}

#[test]
fn unsigned_right_shift_results_with_the_high_bit_set() {
    pins(
        "[(-1)>>>0, (-8)>>>1, (-1.5)>>>0, ('-1')>>>0, (2**31)>>>0, (-1)>>>31, (-1)>>>32].join()",
        "4294967295,2147483644,4294967295,4294967295,2147483648,1,4294967295",
    );
}

#[test]
fn relational_comparison_of_a_number_with_a_bigint() {
    pins(
        "[1<2n, 2.5>1n, 1<=1n, 3>=2n, NaN<1n, Infinity>1n, 1n<2, 2n>1.5, '1'<2n, 2n>'1'].join()",
        "true,true,true,true,false,true,true,true,true,true",
    );
}

#[test]
fn natives_invoke_methods_on_primitive_receivers() {
    pins(
        "[true, 1n, 2, 'x'].toLocaleString()+'|'+[1n, true].join()+'|'+Object(1n).toLocaleString()+'|'+Object(true).toLocaleString()",
        "true,1,2,x|1,true|1|true",
    );
}

#[test]
fn aggregate_error_looks_up_the_iterator_of_primitive_errors() {
    pins(
        "var r=[]; for (var v of [5, true, 1n, Symbol()]) { try { new AggregateError(v); r.push('ok'); } catch (e) { r.push(e.constructor.name); } } r.join()+'|'+new AggregateError('ab').errors.join()",
        "TypeError,TypeError,TypeError,TypeError|a,b",
    );
    pins(
        "var r=[]; for (var v of [5, true, 1n, Symbol()]) { Object.getPrototypeOf(v)[Symbol.iterator]=function*(){ yield 2; yield 3 }; r.push(new AggregateError(v).errors.join(':')); } r.join()",
        "2:3,2:3,2:3,2:3",
    );
}

#[test]
fn disposing_a_disposed_stack_is_a_no_op() {
    pins(
        "var s=new DisposableStack(); s.dispose(); String(s.dispose())+'|'+s.disposed",
        "undefined|true",
    );
}
