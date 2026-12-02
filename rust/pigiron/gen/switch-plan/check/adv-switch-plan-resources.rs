#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const TOOLCHAIN: &str = "1.91.1";
const WASM_TARGET: &str = "wasm32-unknown-unknown";

const RESOURCE_PROBE: &str = r#"#![forbid(unsafe_code)]
use pigiron_switch_plan::{plan_switch, Clause, PlanError};

#[inline(never)]
pub extern "C" fn resource_probe(count: usize, defaults: usize, padding: usize) -> u32 {
    let mut pad = Vec::<u8>::new();
    if pad.try_reserve_exact(padding).is_err() {
        return 4;
    }
    std::hint::black_box(&pad);
    let mut clauses = Vec::new();
    if clauses.try_reserve_exact(count).is_err() {
        return 3;
    }
    clauses.resize(count, Clause::Case);
    clauses[..defaults].fill(Clause::Default);
    let result = match plan_switch(&clauses) {
        Ok(plan) => {
            if plan.steps().len() == 2 * count - defaults + 4 {
                0
            } else {
                6
            }
        }
        Err(PlanError::Capacity) => 1,
        Err(PlanError::DuplicateDefault { clause: 1 }) => 2,
        _ => 5,
    };
    std::hint::black_box(pad);
    result
}

fn main() {
    std::hint::black_box(resource_probe as extern "C" fn(usize, usize, usize) -> u32);
}
"#;

const STEP_CONTRACT: &str = r#"#![forbid(unsafe_code)]

use pigiron_switch_plan::Step;

fn accepts_exact_step_contract(step: Step) {
    match step {
        Step::Discriminant
        | Step::EnterScope
        | Step::Test { clause: _, on_match: _ }
        | Step::Jump { to: _ }
        | Step::Body { clause: _ }
        | Step::LeaveScope => {}
    }
}

fn main() {
    accepts_exact_step_contract(Step::Discriminant);
}
"#;

const RESOURCE_ASSERTION: &str = r#"
const assert = require('node:assert/strict');
const fs = require('node:fs');

const [wasm, maximum, count, defaults, padding, expected] = process.argv.slice(1);
const moduleUnderTest = new WebAssembly.Module(fs.readFileSync(wasm));
const probes = WebAssembly.Module.exports(moduleUnderTest)
  .filter(entry => entry.kind === 'function' && entry.name.endsWith('resource_probe'));
assert.equal(probes.length, 1);

function measure(maximumPages) {
  const memory = new WebAssembly.Memory({ initial: 18, maximum: maximumPages });
  const instance = new WebAssembly.Instance(moduleUnderTest, { env: { memory } });
  let result;
  try {
    result = instance.exports[probes[0].name](Number(count), Number(defaults), Number(padding));
  } catch (error) {
    assert(error instanceof WebAssembly.RuntimeError);
    assert.match(error.stack, /alloc_error_handler/);
    return 'allocation trap';
  }
  const outcome = {
    0: 'success',
    1: 'Capacity',
    2: 'DuplicateDefault(1)',
    5: 'incorrect duplicate index',
    6: 'incorrect step count',
  }[result];
  assert(outcome, `Invalid probe result ${result}`);
  return outcome;
}

function compare(observed, expected, context) {
  if (observed !== expected) {
    console.log(`${context}: expected ${expected}, observed ${observed}`);
    process.exitCode = 73;
  }
}

const roomy = Number(defaults) === 2 ? 'DuplicateDefault(1)' : 'success';
compare(measure(256), roomy, '256-page control');
compare(measure(Number(maximum)), expected, 'bounded plan');
"#;

struct Scratch(PathBuf);

impl Scratch {
    fn create() -> Result<Self, &'static str> {
        let path = std::env::temp_dir().join(format!("pigiron-switch-plan-{}", std::process::id()));
        fs::create_dir(&path).map_err(|_| "could not create switch-plan probe directory")?;
        Ok(Self(path))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn rustc() -> Command {
    let mut command = Command::new("rustup");
    command.args(["run", TOOLCHAIN, "rustc", "--edition=2021"]);
    command
}

fn output(command: &mut Command) -> Result<Output, &'static str> {
    command
        .output()
        .map_err(|_| "could not launch switch-plan probe tool")
}

fn require_success(command: &mut Command) -> Result<(), &'static str> {
    let result = output(command)?;
    if result.status.success() {
        Ok(())
    } else {
        eprintln!("{}", String::from_utf8_lossy(&result.stderr));
        Err("switch-plan probe tool failed")
    }
}

fn compile_library(scratch: &Path, target: Option<&str>) -> Result<PathBuf, &'static str> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs");
    let library = scratch.join("libpigiron_switch_plan.rlib");
    let mut command = rustc();
    if let Some(target) = target {
        command.args(["--target", target]);
    }
    require_success(
        command
            .args([
                "--crate-name",
                "pigiron_switch_plan",
                "--crate-type",
                "rlib",
            ])
            .arg(source)
            .arg("-o")
            .arg(&library),
    )?;
    Ok(library)
}

fn resource_verdict(
    maximum: u32,
    count: u32,
    defaults: u32,
    padding: u32,
    expected: &str,
) -> Result<(), &'static str> {
    let scratch = Scratch::create()?;
    let source = scratch.0.join("probe.rs");
    fs::write(&source, RESOURCE_PROBE).map_err(|_| "could not write resource probe")?;
    let wasm = scratch.0.join("probe.wasm");
    let library = compile_library(&scratch.0, Some(WASM_TARGET))?;
    require_success(
        rustc()
            .args([
                "--target",
                WASM_TARGET,
                "--crate-name",
                "contract_driver",
                "-C",
                "link-dead-code=yes",
                "-C",
                "link-arg=--export-all",
                "-C",
                "link-arg=--import-memory",
                "-C",
                "symbol-mangling-version=v0",
            ])
            .arg("--extern")
            .arg(format!("pigiron_switch_plan={}", library.display()))
            .arg(source)
            .arg("-o")
            .arg(&wasm),
    )?;

    let result = output(
        Command::new("node")
            .args(["-e", RESOURCE_ASSERTION])
            .arg(wasm)
            .args([maximum, count, defaults, padding].map(|value| value.to_string()))
            .arg(expected),
    )?;
    match result.status.code() {
        Some(0) => Ok(()),
        Some(73) => {
            eprintln!("{}", String::from_utf8_lossy(&result.stdout));
            Err("specgraph assertion")
        }
        _ => {
            eprintln!("{}", String::from_utf8_lossy(&result.stderr));
            Err("switch-plan resource probe host failed")
        }
    }
}

// check: SWITCH-PLAN-WORK-1
#[test]
fn reserves_the_actual_step_count_with_a_default() -> Result<(), &'static str> {
    resource_verdict(19, 2614, 1, 72, "success")
}

// check: SWITCH-PLAN-WORK-1
#[test]
fn reservation_failure_returns_capacity_for_a_large_plan() -> Result<(), &'static str> {
    resource_verdict(20, 65_536, 0, 0, "Capacity")
}

// check: SWITCH-PLAN-INPUT-1, SWITCH-PLAN-WORK-1
#[test]
fn reports_duplicate_default_when_output_allocation_would_fail() -> Result<(), &'static str> {
    resource_verdict(20, 65_536, 2, 0, "DuplicateDefault(1)")
}

// check: SWITCH-PLAN-WORK-1
#[test]
fn plans_within_a_budget_that_cannot_hold_an_input_clone() -> Result<(), &'static str> {
    resource_verdict(70, 131_072, 0, 0, "success")
}

// check: SWITCH-PLAN-WORK-1
#[test]
fn plans_within_a_budget_that_cannot_hold_staged_case_indices() -> Result<(), &'static str> {
    resource_verdict(45, 65_536, 0, 0, "success")
}

// check: SWITCH-PLAN-WORK-1
#[test]
fn reserves_before_the_first_output_write() -> Result<(), &'static str> {
    resource_verdict(18, 0, 0, 0, "Capacity")
}

// check: SWITCH-PLAN-LAYOUT-1
#[test]
fn step_enum_supports_downstream_exhaustive_matches() -> Result<(), &'static str> {
    let scratch = Scratch::create()?;
    let source = scratch.0.join("step_contract.rs");
    fs::write(&source, STEP_CONTRACT).map_err(|_| "could not write Step contract probe")?;
    let library = compile_library(&scratch.0, None)?;
    let result = output(
        rustc()
            .arg("--extern")
            .arg(format!("pigiron_switch_plan={}", library.display()))
            .arg(source)
            .arg("-o")
            .arg(scratch.0.join("step_contract")),
    )?;
    if result.status.success() {
        return Ok(());
    }
    let diagnostics = String::from_utf8_lossy(&result.stderr);
    eprintln!("{diagnostics}");
    if diagnostics.contains("error[E0004]") && diagnostics.contains("pigiron_switch_plan::Step") {
        Err("specgraph assertion")
    } else {
        Err("could not compile downstream Step contract probe")
    }
}
