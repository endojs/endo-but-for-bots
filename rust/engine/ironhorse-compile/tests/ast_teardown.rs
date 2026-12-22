//! Dropping a parsed tree grows with the tree, not faster. Run serially in
//! release mode, like `performance_bench`.
//!
//! The allocation-free teardown (`impl Drop for Node`, STACK-DEPTH-REFACTOR.md
//! D1c) once parked every node's child list as the next worklist, which kept
//! each buffer alive until its whole subtree was gone. Dropping the
//! `branches` shape at 32,000 statements then took 25 to 33 times as long as
//! at 4,000, over 8 times the source, and was a quarter of the compile. The
//! heap-stack teardown it replaced, and the teardown now, which moves children
//! into slots earlier pops freed when they fit, take 13 to 16 times as long.
//! The bound, 20 times, sits between the two; F065's own 15.625 is too
//! close to what the heap-stack teardown measured for a stable test.

use std::time::Instant;

use ironhorse_compile::{Item, Parser};

/// The `branches` shape of `performance_bench`'s `compiler_growth`.
fn branches(n: usize) -> String {
    "if(a00000){b00000;}else{c00000;}".repeat(n)
}

/// The least time, in seconds, to drop the tree `source` parses to, over
/// seven parses: the least is the least disturbed by other work.
fn drop_seconds(source: &str) -> f64 {
    let mut times = Vec::new();
    for _ in 0..7 {
        let mut parser = Parser::new(source, false, false).expect("fixture lexes");
        let root: Item = parser.parse_program(false).expect("fixture parses");
        drop(parser);
        let start = Instant::now();
        drop(root);
        times.push(start.elapsed().as_secs_f64());
    }
    times.into_iter().fold(f64::INFINITY, f64::min)
}

#[test]
#[ignore = "AST teardown growth benchmark: nightly release lane"]
fn ast_teardown_grows_with_the_tree() {
    assert!(!cfg!(debug_assertions), "benchmark requires --release");
    let small = drop_seconds(&branches(4_000));
    let large = drop_seconds(&branches(32_000));
    let growth = large / small;
    let limit = 20.0;
    println!("AST_TEARDOWN branches small={small:.6} large={large:.6} growth={growth:.3} limit={limit:.3}");
    assert!(
        growth < limit,
        "dropping 8 times the tree took {growth:.3} times as long (limit {limit:.3})"
    );
}
