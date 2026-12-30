//! `ironhorse-xst` takes its heap budget from the host's flags
//! (`--heap-slots=N`, `--heap-chunk-bytes=N`), while the test262 grade keeps
//! the default profile, so a heap-ceiling halt in a grade is the same verdict
//! on every host.
use std::process::Command;

use ironhorse_262::{run_script_source, run_script_source_under, GRADING_HEAP_BUDGET};
use ironhorse_vm::{Halt, HeapBudget};

/// Keeps more objects alive at once than the default slot ceiling holds.
const OVER_THE_DEFAULT: &str =
    "var keep = []; for (var i = 0; i < 700000; i++) { keep.push({a: i}); }\n";

fn host(args: &[&str], source: &str) -> (i32, String) {
    let dir = std::env::temp_dir().join(format!("ih-xst-budget-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("case-{}.js", args.len()));
    std::fs::write(&file, source).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_ironhorse-xst"))
        .args(args)
        .arg(&file)
        .output()
        .unwrap();
    let _ = std::fs::remove_file(&file);
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn the_grade_keeps_the_default_profile() {
    assert_eq!(GRADING_HEAP_BUDGET, HeapBudget::DEFAULT);
}

#[test]
fn the_default_budget_halts_where_a_larger_one_finishes() {
    let graded = run_script_source(OVER_THE_DEFAULT).unwrap();
    assert_eq!(graded.halt, Halt::HeapExhausted);
    let under_default = run_script_source_under(OVER_THE_DEFAULT, HeapBudget::DEFAULT).unwrap();
    assert_eq!(under_default.halt, Halt::HeapExhausted);
    assert_eq!(under_default.meter_raw, graded.meter_raw);
    let larger = HeapBudget {
        slots: 4_000_000,
        ..HeapBudget::DEFAULT
    };
    let roomy = run_script_source_under(OVER_THE_DEFAULT, larger).unwrap();
    assert!(roomy.completed, "{:?}", roomy.halt);
}

#[test]
fn the_host_flags_set_the_budget() {
    let (code, stderr) = host(&[], OVER_THE_DEFAULT);
    assert_eq!(code, 1);
    assert_eq!(
        stderr.trim(),
        "InternalError: ironhorse halted: HeapExhausted"
    );

    let (code, stderr) = host(&["--heap-slots=4000000"], OVER_THE_DEFAULT);
    assert_eq!((code, stderr.as_str()), (0, ""));

    // A chunk budget below what the run needs halts it, the same way.
    let (code, stderr) = host(&["--heap-chunk-bytes=0"], "1;\n");
    assert_eq!(code, 1);
    assert_eq!(
        stderr.trim(),
        "InternalError: ironhorse halted: HeapExhausted"
    );

    let (code, stderr) = host(&["--heap-slots=lots"], "1;\n");
    assert_eq!(code, 2);
    assert!(
        stderr.contains("--heap-slots needs a whole number"),
        "{stderr}"
    );
}
