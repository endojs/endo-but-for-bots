//! The host-boundary render is unmetered, so its output is capped: a guest
//! cannot buy an unbounded host string for a handful of computrons.
use ironhorse_vm::{parse_symbols, Interp, RunOutcome};

/// `MAX_RENDER_BYTES` (64 MiB) plus room for the truncation marker.
const CEILING: usize = (64 << 20) + 64;

fn run(source: &str) -> RunOutcome {
    let (code, symbols) = ironhorse_compile::compile_atoms(source).unwrap();
    let mut interp = Interp::new();
    interp.link_intrinsics(&parse_symbols(&symbols));
    interp.run(&code)
}

#[test]
fn a_wide_holey_completion_renders_to_the_cap() {
    // A hundred million holes cost no heap and a few computrons; uncapped,
    // they rendered to a 99,999,999-byte string of commas.
    let out = run("const a = []; a.length = 100000000; a");
    assert!(out.completed, "{:?}", out.halt);
    assert!(out.result.len() <= CEILING, "{} bytes", out.result.len());
    assert!(out.result.starts_with(",,,,"));
    assert!(out.result.ends_with("...<render truncated>"));
}

#[test]
fn a_wide_holey_throw_renders_to_the_cap() {
    let out = run("const a = []; a.length = 100000000; throw a");
    let rendered = out.halt.thrown_rendering().expect("an uncaught throw");
    assert!(rendered.len() <= CEILING, "{} bytes", rendered.len());
    assert!(rendered.ends_with("...<render truncated>"));
}

#[test]
fn many_references_to_one_long_string_render_to_the_cap() {
    // One 200,000-character string held 1,000 times rendered to 200 MB.
    let out = run("const s = 'A'.repeat(200000); const a = new Array(1000); \
         for (let i = 0; i < 1000; i++) a[i] = s; a");
    assert!(out.completed, "{:?}", out.halt);
    assert!(out.result.len() <= CEILING, "{} bytes", out.result.len());
    assert!(out.result.ends_with("...<render truncated>"));
}

#[test]
fn a_render_under_the_cap_is_unchanged() {
    for (source, expected) in [
        ("[1,2,3]", "1,2,3"),
        ("const a = []; a.length = 4; a", ",,,"),
        ("[[1,[2]],'x',null,undefined]", "1,2,x,,"),
        ("'A'.repeat(1000)", &*"A".repeat(1000)),
    ] {
        let out = run(source);
        assert!(out.completed, "{source}: {:?}", out.halt);
        assert_eq!(out.result, expected, "{source}");
    }
}
