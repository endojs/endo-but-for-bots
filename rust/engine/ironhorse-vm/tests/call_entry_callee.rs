//! Entering a user-function call reads the callee's body start, global and
//! closure environment from one probe of the function table
//! (`Interp::enter_call`). Each case here takes one of those reads, or the
//! refusals before them, and checks what the callee sees.
mod common;
use common::TestCompiler;

use ironhorse_vm::{parse_symbols, Interp};

/// Run `source` on a default machine on a thread with the engine's native
/// stack, and give its completion.
fn result(source: &str) -> String {
    std::thread::Builder::new()
        .stack_size(ironhorse_vm::NATIVE_STACK_BYTES)
        .spawn({
            let source = source.to_string();
            move || {
                let (code, symbols) = ironhorse_compile::compile_atoms(&source).unwrap();
                let mut machine = Interp::new();
                machine.set_source_compiler(std::rc::Rc::new(TestCompiler));
                machine.link_intrinsics(&parse_symbols(&symbols));
                let outcome = machine.run(&code);
                assert!(outcome.completed, "{source}: {:?}", outcome.halt);
                outcome.result
            }
        })
        .unwrap()
        .join()
        .unwrap()
}

#[test]
fn arguments_survive_the_truncation_of_the_callers_stack() {
    // The caller's pending operands sit below the callee's frame; entering
    // the call truncates the value stack to the frame's base, so the
    // callee's arguments must already be its own.
    assert_eq!(
        result(
            "function g() { return arguments.length + ':' + arguments[0] + ':' + arguments[2]; } \
             function f(a) { var t = [1, 2]; return 'x' + (t.length + g(a, t.length, a * 2)); } \
             'MARK' + f(21)"
        ),
        "MARKx23:21:42",
    );
    assert_eq!(
        result(
            "function rest(a, ...more) { return a + '|' + more.join(','); } \
             function apply() { return rest.apply(null, [1, 2, 3, 4]); } \
             'p' + apply() + rest(9)"
        ),
        "p1|2,3,49|",
    );
}

#[test]
fn a_deep_recursion_returns_to_its_first_frame_with_its_arguments() {
    assert_eq!(
        result(
            "function down(n, tag) { if (n === 0) return 0; \
             var r = down(n - 1, tag + 1); return r + 1 + (tag === arguments[1] ? 0 : 1000); } \
             var t = ''; for (var i = 0; i < 3; i++) t += down(200, 0) + ';'; t"
        ),
        "200;200;200;",
    );
}

#[test]
fn a_function_defined_in_with_resolves_free_names_through_it() {
    // The callee's closure environment chains to the `with` object.
    assert_eq!(
        result(
            "var x = 'global'; var o = { x: 'with' }; var f; \
             with (o) { f = function () { return x; }; } \
             function g() { return x; } f() + ':' + g()"
        ),
        "with:global",
    );
}

#[test]
fn a_function_from_a_compartment_runs_against_its_own_global() {
    assert_eq!(
        result(
            "var x = 'outer'; var c = new Compartment(); c.globalThis.x = 'inner'; \
             var f = c.evaluate('(function (y) { return x + y; })'); \
             f(':a') + '|' + x"
        ),
        "inner:a|outer",
    );
}

#[test]
fn a_callee_that_is_not_a_user_function_throws_a_catchable_type_error() {
    let attempt = "function attempt(f) { try { return 'returned ' + f(); } \
                   catch (e) { return e.name + ': ' + e.message; } } ";
    assert_eq!(
        result(&format!(
            "{attempt} attempt(function () {{ var n = 1; return n(); }})"
        )),
        "TypeError: call: not a function",
    );
    assert_eq!(
        result(&format!(
            "{attempt} attempt(function () {{ var a = () => 1; return new a(); }})"
        )),
        "TypeError: new: not a constructor",
    );
}
