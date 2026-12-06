//! In-process ordinary control for the frozen R3 pending-finally inputs.
//! The frozen root Scripts use a shared Machine crank. Their guest-created
//! children inherit the production compiler and use the legacy strict Eval
//! bridge. The AOT trial instead binds exact sources to strict Script artifacts
//! and per-child grants. This control does not use native delivery or a store.

use std::{cell::RefCell, rc::Rc};

use ironhorse_compile::{
    compile_atoms_units_with_meter, tokenize, Goal, Lexeme, ParseMeter, Token,
};
use ironhorse_runtime::IronhorseSourceCompiler;
use ironhorse_vm::{
    Compartment, HostCallContext, HostCallError, HostCallable, HostCallableId, HostResult, Machine,
    Meter,
};

const INPUTS: &str =
    include_str!("../../targets/native/fixtures/native-aot-trial/combined-inputs.json");
const EXPECTED: &str =
    include_str!("../../targets/native/fixtures/native-aot-trial/combined-expected.json");

fn fixture_value<'a>(fixture: &'a [Lexeme], key: &str) -> &'a [Lexeme] {
    let units: Vec<_> = key.encode_utf16().collect();
    let mut keys = fixture.windows(2).enumerate().filter(|(_, pair)| {
        pair[0].token == Token::String
            && pair[0].string.as_deref() == Some(&units)
            && pair[1].token == Token::Colon
    });
    let (key_index, _) = keys.next().expect("fixture key");
    assert!(keys.next().is_none(), "duplicate fixture key {key}");
    &fixture[key_index + 2..]
}

fn expected_records(fixture: &[Lexeme], key: &str) -> String {
    let value = fixture_value(fixture, key);
    assert_eq!(value[0].token, Token::LeftBracket);
    let mut depth = 0;
    for token in value {
        match token.token {
            Token::LeftBracket => depth += 1,
            Token::RightBracket => depth -= 1,
            Token::Integer | Token::Comma => {}
            other => panic!("unexpected expected-record token {other:?}"),
        }
        if depth == 0 {
            return EXPECTED[value[0].start..token.end]
                .split_whitespace()
                .collect();
        }
    }
    panic!("unterminated expected rows for {key}");
}

#[derive(Default)]
struct Records(RefCell<Vec<String>>);

impl HostCallable for Records {
    fn call<'scope>(&self, cx: &mut HostCallContext<'scope>) -> HostResult<'scope> {
        let units = cx
            .string_units(cx.argument(0))
            .ok_or(HostCallError::Refuse)?;
        let record = String::from_utf16(&units).map_err(|_| HostCallError::Refuse)?;
        self.0.borrow_mut().push(record);
        Ok(cx.undefined())
    }
}

impl Records {
    fn take(&self) -> String {
        format!("[{}]", self.0.take().join(","))
    }
}

fn crank(machine: &Machine, root: &Compartment, label: &str, units: &[u16]) -> String {
    let (code, symbols) =
        compile_atoms_units_with_meter(units, Goal::Script, true, ParseMeter::new()).unwrap();
    let outcome = machine.evaluate_compartment_with_symbols_continuing_meter_shared(
        root,
        code.into(),
        &symbols,
        Meter::new(),
        None,
    );
    assert!(outcome.completed, "{label}: {:?}", outcome.halt);
    assert!(outcome.unhandled_rejection.is_none(), "{label}");
    println!(
        "{label}: raw={} dispatches={}",
        outcome.meter_raw_this_run, outcome.dispatched_this_run
    );
    outcome.result
}

fn check_branch(settlement: &str, finish: &str) {
    let inputs = tokenize(INPUTS).unwrap();
    let expected = tokenize(EXPECTED).unwrap();

    let machine = Machine::new();
    machine
        .set_source_compiler(Rc::new(IronhorseSourceCompiler))
        .unwrap();
    let mut root = machine.start_compartment();
    let records = Rc::new(Records::default());
    let service = HostCallableId {
        name: "ironhorse-test:native-aot-combined-record".into(),
        abi: 1,
    };
    machine
        .register_host_callable(service.clone(), records.clone())
        .unwrap();
    let callback = machine
        .host_function(&root, &service, "recordBytes", 1, &[])
        .unwrap();
    root.define_global_value("recordBytes", &callback).unwrap();
    // The ordinary host callback takes strings. Adapt the frozen fixture's
    // Uint8Array emit endowment once, before running any fixture Script.
    let setup = r#"
        globalThis.emit = ((record, ArrayType, from, stringify) => bytes => {
            if (!(bytes instanceof ArrayType)) throw new TypeError("expected Uint8Array");
            record(stringify(from(bytes)));
        })(recordBytes, Uint8Array, Array.from, JSON.stringify);
    "#;
    crank(
        &machine,
        &root,
        "emit setup",
        &setup.encode_utf16().collect::<Vec<_>>(),
    );
    assert_eq!(records.take(), "[]");

    for (input, transcript) in [
        ("seed", "seed"),
        ("prefix", "prefix"),
        (settlement, settlement),
        ("finish", finish),
        ("observe", "observe"),
    ] {
        let source = fixture_value(&inputs, input)[0].string.as_deref().unwrap();
        crank(&machine, &root, input, source);
        // The result's preattached reaction is absent through settlement and
        // present exactly once after finish. The effects also pin nested FIFO.
        assert_eq!(
            records.take(),
            expected_records(&expected, transcript),
            "{settlement}/{input}"
        );
    }

    // Both ordinary children inherit compiler authority. The exact mapped
    // probe therefore reports no second-child refusal in this control.
    let probe = fixture_value(&inputs, "mappedReopen")[0]
        .string
        .as_deref()
        .unwrap();
    crank(&machine, &root, "ordinary mapped probe", probe);
    assert_eq!(expected_records(&expected, "mappedReopen"), "[[7,1]]");
    assert_eq!(records.take(), "[[7,0]]");
    let second_home = r#"second.evaluate("globalThis.home;");"#;
    assert_eq!(
        crank(
            &machine,
            &root,
            "second child home",
            &second_home.encode_utf16().collect::<Vec<_>>()
        ),
        "8"
    );
    assert_eq!(records.take(), "[]");
}

#[test]
fn frozen_pending_finally_runs_via_ordinary_guest_compartments() {
    std::thread::Builder::new()
        .stack_size(ironhorse_vm::NATIVE_STACK_BYTES)
        .spawn(|| {
            check_branch("fulfill", "finishFulfill");
            check_branch("reject", "finishReject");
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn combined_artifacts_admit_the_frozen_sites_and_preserve_their_source_context() {
    use ironhorse_compile::aot_producer::envelope;
    use ironhorse_vm::aot::{
        combined_source_digest, compiled_combined_metadata, ColdVerificationBudget, Refusal,
        SourceBinding, SuspensionSite, VerifiedCombinedScript, COMBINED_PROFILE,
        MAPPED_SCRIPT_CONTEXT, MAX_VERIFIER_SCRATCH, MAX_VERIFIER_WORK, TRUSTED_SCRIPT_CONTEXT,
    };

    let inputs = tokenize(INPUTS).unwrap();
    let mut cold = ColdVerificationBudget::default();
    for (name, context) in [
        ("child", MAPPED_SCRIPT_CONTEXT),
        ("homeProbe", MAPPED_SCRIPT_CONTEXT),
        ("seed", TRUSTED_SCRIPT_CONTEXT),
        ("prefix", TRUSTED_SCRIPT_CONTEXT),
        ("fulfill", TRUSTED_SCRIPT_CONTEXT),
        ("reject", TRUSTED_SCRIPT_CONTEXT),
        ("finish", TRUSTED_SCRIPT_CONTEXT),
        ("observe", TRUSTED_SCRIPT_CONTEXT),
        ("mappedReopen", TRUSTED_SCRIPT_CONTEXT),
    ] {
        let source = fixture_value(&inputs, name)[0].string.as_deref().unwrap();
        let (code, symbols) =
            compile_atoms_units_with_meter(source, Goal::Script, true, ParseMeter::new()).unwrap();
        let metadata = compiled_combined_metadata(&code, &symbols)
            .unwrap_or_else(|err| panic!("{name} metadata: {err:?}"));
        let wire = envelope(
            COMBINED_PROFILE,
            combined_source_digest(context, source).unwrap(),
            &code,
            &symbols,
            &metadata,
        );
        let verified = cold
            .verify_combined_script(&wire)
            .unwrap_or_else(|err| panic!("{name} cold open: {err:?}"));
        let root_binding = SourceBinding {
            artifact_id: *verified.artifact_id(),
            context: TRUSTED_SCRIPT_CONTEXT,
            entry: 0,
            source,
        };
        assert_eq!(
            verified.authorize_root(&root_binding, source).is_ok(),
            context == TRUSTED_SCRIPT_CONTEXT
        );
        let sites: Vec<_> = verified.suspension_sites().collect();
        if name != "child" {
            assert!(sites.is_empty(), "{name}");
            continue;
        }
        // From ordinary disassembly of the child, including the lexical
        // prefix at each AWAIT and the catch cut before the first one.
        assert_eq!(verified.entry_for_body(312, 495).unwrap().index, 7);
        assert_eq!(
            sites,
            [
                SuspensionSite {
                    entry: 7,
                    instruction: 332,
                    resume: 333,
                    operands: 0,
                    locals: 6,
                    handlers: 1,
                    pending_mask: 1
                },
                SuspensionSite {
                    entry: 7,
                    instruction: 742,
                    resume: 743,
                    operands: 0,
                    locals: 6,
                    handlers: 0,
                    pending_mask: 6
                },
            ]
        );
        let (_, usage) = VerifiedCombinedScript::verify_with_limits(
            &wire,
            MAX_VERIFIER_WORK,
            MAX_VERIFIER_SCRATCH,
        )
        .unwrap();
        VerifiedCombinedScript::verify_with_limits(&wire, usage.work, usage.peak_scratch).unwrap();
        for (work, scratch) in [
            (usage.work - 1, usage.peak_scratch),
            (usage.work, usage.peak_scratch - 1),
        ] {
            assert!(matches!(
                VerifiedCombinedScript::verify_with_limits(&wire, work, scratch),
                Err(Refusal::Limit)
            ));
        }
        for row in 0..2 {
            let start = wire.len() - (2 - row) * 20;
            for offset in [0, 2, 3, 4, 8, 12, 14, 16, 18] {
                let mut changed = wire.clone();
                changed[start + offset] ^= 1;
                assert!(
                    matches!(
                        VerifiedCombinedScript::verify(&changed),
                        Err(Refusal::Malformed)
                    ),
                    "row {row} field {offset}"
                );
            }
        }
    }
}
