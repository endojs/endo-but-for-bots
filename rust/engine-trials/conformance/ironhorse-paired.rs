#![forbid(unsafe_code)]

// Trial-only host, installed as ironhorse-262/src/bin/ironhorse_paired.rs
// in a scratch archive. Request frames are little-endian u32 lengths
// followed by UTF-8: body first, then zero or more harness scripts.
use ironhorse_262::{compile_failure_name, IronhorseSourceCompiler};
use ironhorse_compile::{compile_atoms_goal, Goal, ParseError};
use ironhorse_vm::{parse_symbols, value::Payload, Halt, Interp, RunOutcome};
use std::{
    io::{self, Read},
    rc::Rc,
};

const ASYNC_HOST: &str = r#"
globalThis.__pairedAsyncSignal = "pending";
globalThis.print = message => {
  if (typeof message !== "string") return;
  if (message === "Test262:AsyncTestComplete") {
    globalThis.__pairedAsyncSignal =
      globalThis.__pairedAsyncSignal === "pending" ? "complete" : "failed";
  } else if (message.startsWith("Test262:AsyncTestFailure:")) {
    globalThis.__pairedAsyncSignal = "failed";
  }
};
"#;

type Compiled = (Vec<u8>, Vec<u8>);

fn compile(source: &str, strict: bool) -> Result<Compiled, ParseError> {
    compile_atoms_goal(source, Goal::Script, strict)
}

fn execute(interp: &mut Interp, (code, symbols): Compiled) -> Result<RunOutcome, String> {
    let names = parse_symbols(&symbols);
    let linked = interp
        .relink_crank(&code, &names)
        .map_err(|error| format!("relink: {error:?}"))?;
    Ok(interp.run(&linked))
}

fn emit(status: &str, phase: &str, kind: &str, detail: impl AsRef<str>) {
    let detail = detail.as_ref().replace(['\n', '\r', '\t'], " ");
    println!("{status}\t{phase}\t{kind}\t{detail}");
}

fn compile_failure(error: ParseError, phase: &str) {
    if compile_failure_name(&error) == "SyntaxError" {
        emit("throw", phase, "SyntaxError", error.to_string());
    } else {
        use ironhorse_compile::ParseErrorKind;
        let status = if matches!(error.kind, ParseErrorKind::Unsupported) {
            "unimplemented"
        } else {
            "resource"
        };
        emit(status, phase, "", error.to_string());
    }
}

fn runtime_failure(interp: &Interp, outcome: RunOutcome, phase: &str) {
    let halt = outcome.halt;
    match halt {
        Halt::Throw { value, rendered } => {
            // Use the construction-time native error kind. A thrown string
            // that happens to start with "TypeError" is not a TypeError.
            let kind = match value.value {
                Payload::Reference(id) => interp
                    .errors_snapshot()
                    .into_iter()
                    .find_map(|(owner, kind, _, _)| (owner == id.0).then_some(kind)),
                _ => None,
            };
            emit("throw", phase, kind.unwrap_or(""), rendered);
        }
        Halt::NotImplemented(label) => emit("unimplemented", phase, "", label),
        Halt::MeterAbort
        | Halt::HeapExhausted
        | Halt::HostAllocationFailed
        | Halt::StackOverflow(_)
        | Halt::ReentryLimit { .. }
        | Halt::Refused(_) => {
            emit("resource", phase, "", format!("{halt:?}"));
        }
        _ => emit("engine-error", phase, "", format!("{halt:?}")),
    }
}

fn take_frame<'a>(input: &mut &'a [u8]) -> &'a str {
    let len = u32::from_le_bytes(input[..4].try_into().unwrap()) as usize;
    let source = std::str::from_utf8(&input[4..4 + len]).unwrap();
    *input = &input[4 + len..];
    source
}

fn run() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let mut bytes = Vec::new();
    io::stdin().read_to_end(&mut bytes).unwrap();
    let mut input = bytes.as_slice();
    let body = match compile(take_frame(&mut input), true) {
        Ok(body) => body,
        Err(error) => return compile_failure(error, "parse"),
    };
    if args.iter().any(|arg| arg == "--parse") {
        return emit("normal", "parse", "", "");
    }

    let mut interp = Interp::new();
    interp.install_test262_host();
    interp.link_intrinsics(&[]);
    interp.set_source_compiler(Rc::new(IronhorseSourceCompiler));
    interp.arm_meter(50_000_000, Box::new(|_| false));

    let mut setup = Vec::new();
    if args.iter().any(|arg| arg == "--locked") {
        setup.push(("lockdown".to_owned(), "lockdown();"));
    }
    let is_async = args.iter().any(|arg| arg == "--async");
    let strict_helpers = !args.iter().any(|arg| arg == "--loose-helpers");
    if is_async {
        setup.push(("async-host".to_owned(), ASYNC_HOST));
    }
    let mut i = 0;
    while !input.is_empty() {
        setup.push((format!("harness-{i}"), take_frame(&mut input)));
        i += 1;
    }
    setup.push(("runtime".to_owned(), ""));
    for (phase, source) in setup {
        let is_body = phase == "runtime";
        let compiled = if is_body {
            body.clone()
        } else {
            match compile(source, strict_helpers) {
                Ok(code) => code,
                Err(error) => return compile_failure(error, &phase),
            }
        };
        match execute(&mut interp, compiled) {
            Ok(outcome) if !outcome.completed => {
                return runtime_failure(&interp, outcome, &phase);
            }
            Ok(outcome) if is_body => {
                let async_complete = is_async
                    && interp.global_string("__pairedAsyncSignal").as_deref() == Some("complete");
                return emit(
                    "normal",
                    &phase,
                    if async_complete { "async-complete" } else { "" },
                    outcome.result,
                );
            }
            Ok(_) => {}
            Err(error) => return emit("engine-error", &phase, "", error),
        }
        if is_async
            && !matches!(phase.as_str(), "lockdown" | "async-host")
            && interp.global_string("__pairedAsyncSignal").as_deref() != Some("pending")
        {
            return emit("engine-error", &phase, "", "premature async completion");
        }
    }
}

fn main() {
    std::thread::Builder::new()
        .stack_size(ironhorse_vm::NATIVE_STACK_BYTES)
        .spawn(run)
        .unwrap()
        .join()
        .unwrap();
}
