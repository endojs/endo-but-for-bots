#![forbid(unsafe_code)]

//! TEST262-RUN-1. This executable is a test host for the implemented PigIron slices.
use pigiron::{
    compiler::CompileError,
    program_wire::{compile_artifact, install, CompiledArtifact, ProgramError, WireError},
    store::{MemoryStore, Store, StoreGroup},
    syntax::{classify_script, ParseStatus},
    vm::{create_compartment, evaluate, DeliveryProgress, Evaluation, GuestError},
};
use serde_json::{json, Value};
use std::io::{self, Read};

const COMPARTMENT: u64 = 1;
const SCRIPT_FUEL: u64 = 1_000_000;

fn harness_error(detail: impl std::fmt::Display) -> Value {
    json!({"status":"harness-error","detail":detail.to_string()})
}

fn compile(source: &str) -> Result<CompiledArtifact, Value> {
    compile_artifact(source).map_err(|error| match error {
        ProgramError::Compile(CompileError::Syntax | CompileError::Unsupported) => {
            // The lowering parser can reject grammar beyond its slice. Only the
            // strict-delete classifier establishes an ECMAScript early error here.
            if classify_script(source) == ParseStatus::SyntaxError {
                json!({"status":"throw","phase":"parse","type":"SyntaxError","harnessEvaluated":0})
            } else {
                json!({"status":"unimplemented"})
            }
        }
        ProgramError::Compile(CompileError::SourceLimit) => harness_error("source limit"),
        ProgramError::Wire(WireError::Bounds) => harness_error("artifact limit"),
        error => harness_error(format!("Script compilation failed: {error:?}")),
    })
}

fn execute(
    group: &mut impl StoreGroup,
    source: &str,
    artifact: &CompiledArtifact,
    harness_evaluated: usize,
) -> Result<Value, Value> {
    install(group, COMPARTMENT, artifact).map_err(harness_error)?;
    let (progress, completion) =
        evaluate(group, COMPARTMENT, source, SCRIPT_FUEL).map_err(harness_error)?;
    match (progress, completion) {
        (DeliveryProgress::Quiescent { .. }, Some(Evaluation::Completed(_))) => Ok(
            json!({"status":"normal","harnessEvaluated":harness_evaluated,"asyncComplete":false}),
        ),
        (DeliveryProgress::Quiescent { .. }, Some(Evaluation::Abrupt(error))) => {
            let name = match error {
                GuestError::TypeError => "TypeError",
                GuestError::ReferenceError => "ReferenceError",
                GuestError::RangeError => "RangeError",
                GuestError::SyntaxError => "SyntaxError",
                GuestError::Unsupported => return Ok(json!({"status":"unimplemented"})),
            };
            Ok(
                json!({"status":"throw","phase":"runtime","type":name,"harnessEvaluated":harness_evaluated}),
            )
        }
        (DeliveryProgress::FuelExhausted { .. }, _) => Err(harness_error("fuel exhausted")),
        (DeliveryProgress::ResourceExhausted { resource, .. }, _) => {
            Err(harness_error(format!("resource exhausted: {resource}")))
        }
        _ => Err(harness_error("Script did not produce an evaluation")),
    }
}

fn run(request: &Value) -> Result<Value, Value> {
    let malformed = || harness_error("invalid request");
    let source = request["source"].as_str().ok_or_else(malformed)?;
    let harness = request["harness"].as_array().ok_or_else(malformed)?;

    // Compile before initializing the Realm or allowing harness side effects.
    let artifact = compile(source)?;
    if request["negativePhase"] == "parse" {
        return Ok(json!({"status":"normal","phase":"parse","harnessEvaluated":0}));
    }

    let store = MemoryStore::new();
    let mut group = store.begin(None).map_err(harness_error)?;
    create_compartment(&mut group, COMPARTMENT, &[]).map_err(harness_error)?;
    for (index, script) in harness.iter().enumerate() {
        let script = script.as_str().ok_or_else(malformed)?;
        let result = compile(script)
            .and_then(|artifact| execute(&mut group, script, &artifact, index))
            .unwrap_or_else(|result| result);
        match result["status"].as_str() {
            Some("normal") => {}
            Some("unimplemented") => return Ok(result),
            _ => {
                return Err(harness_error(format!(
                    "harness script {index} failed: {result}"
                )))
            }
        }
    }
    execute(&mut group, source, &artifact, harness.len())
}

fn main() {
    let mut input = String::new();
    let result = io::stdin()
        .read_to_string(&mut input)
        .ok()
        .and_then(|_| serde_json::from_str(&input).ok())
        .map(|request| run(&request).unwrap_or_else(|err| err))
        .unwrap_or_else(|| harness_error("invalid input"));
    println!("{result}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn harness_and_test_share_only_their_cases_realm() {
        assert_eq!(
            run(&json!({
                "harness": ["let shared = 7;", "shared = shared + 1;"],
                "source": "if (shared !== 8) { missing(); }"
            })),
            Ok(json!({"status":"normal","harnessEvaluated":2,"asyncComplete":false}))
        );
        assert_eq!(
            run(&json!({"harness":[],"source":"shared"})),
            Ok(json!({
                "status":"throw","phase":"runtime","type":"ReferenceError","harnessEvaluated":0
            }))
        );
    }

    #[test]
    fn parse_negative_stops_before_execution() {
        let harness = ["mustNotExecute()"];
        assert_eq!(
            run(&json!({
                "harness":harness,"source":"'use strict'; delete x;","negativePhase":"parse"
            })),
            Err(json!({
                "status":"throw","phase":"parse","type":"SyntaxError","harnessEvaluated":0
            }))
        );
        assert_eq!(
            run(&json!({
                "harness":harness,"source":"mustNotExecute();","negativePhase":"parse"
            })),
            Ok(json!({"status":"normal","phase":"parse","harnessEvaluated":0}))
        );
        assert_eq!(
            run(&json!({
                "harness":harness,"source":"const { x } = { x: 1 };","negativePhase":"parse"
            })),
            Err(json!({"status":"unimplemented"}))
        );
    }

    #[test]
    fn unsupported_execution_does_not_produce_a_guest_throw() {
        assert_eq!(
            run(&json!({
                "harness":[],"source":"let items = [1]; items.length = 0;",
                "negativePhase":"runtime"
            })),
            Ok(json!({"status":"unimplemented"}))
        );
    }

    #[test]
    fn harness_traps_and_fuel_exhaustion_are_harness_failures() {
        assert_eq!(
            run(&json!({
                "harness":["missing()"],"source":"1","negativePhase":"runtime"
            }))
            .unwrap_err()["status"],
            "harness-error"
        );
        assert_eq!(
            run(&json!({
                "harness":[],"source":"while (true) {}","negativePhase":"runtime"
            })),
            Err(harness_error("fuel exhausted"))
        );
    }
}
