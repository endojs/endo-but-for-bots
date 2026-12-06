//! Pinned, offline Test262 comparison of the native D1 and D2 schedules.
#![cfg(feature = "deterministic-math")]

use ironhorse_compile::{compile_atoms_goal, Goal};
use ironhorse_vm::{
    parse_symbols, DeliveryCompletion, DeliveryControl, DeliveryLimits, DeliveryOutcome, Interp,
};
use std::{path::Path, process::Command, rc::Rc};

const REVISION: &str = "be13516fb6441b950ba8a3df97eb34062c186972";
const SUITES: [(&str, usize); 2] = [("ctors", 28), ("ctors-bigint", 31)];

// Permit the observed lockdown throws to improve while detecting a shared regression.
const KNOWN_THROWS: &[&str] = &[
    "ctors/object-arg/iterated-array-with-modified-array-iterator.js",
    "ctors/object-arg/proto-from-ctor-realm.js",
    "ctors/object-arg/throws-setting-obj-to-primitive-typeerror.js",
    "ctors/object-arg/throws-setting-obj-to-primitive.js",
    "ctors/object-arg/throws-setting-obj-tostring.js",
    "ctors/object-arg/throws-setting-obj-valueof-typeerror.js",
    "ctors/object-arg/throws-setting-obj-valueof.js",
    "ctors-bigint/object-arg/proto-from-ctor-realm.js",
    "ctors-bigint/object-arg/throws-setting-obj-to-primitive-typeerror.js",
    "ctors-bigint/object-arg/throws-setting-obj-to-primitive.js",
    "ctors-bigint/object-arg/throws-setting-obj-tostring.js",
    "ctors-bigint/object-arg/throws-setting-obj-valueof-typeerror.js",
    "ctors-bigint/object-arg/throws-setting-obj-valueof.js",
];

fn git(corpus: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(corpus)
        .args(args)
        .output()
        .expect("run local corpus git");
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("UTF-8 corpus")
}

fn blob(corpus: &Path, path: &str) -> String {
    git(corpus, &["cat-file", "blob", &format!("{REVISION}:{path}")])
}

fn harness(corpus: &Path, source: &str) -> String {
    let (_, metadata) = source.split_once("/*---").expect("Test262 front matter");
    let (metadata, _) = metadata.split_once("---*/").expect("closed front matter");
    assert!(
        !metadata
            .lines()
            .any(|line| line.starts_with("flags:") || line.starts_with("negative:")),
        "pinned cases are positive Script cases with no special flags"
    );
    // All includes lists in the pinned roster use the inline form.
    let includes = metadata
        .lines()
        .find_map(|line| line.strip_prefix("includes:"))
        .into_iter()
        .flat_map(|list| {
            list.trim()
                .strip_prefix('[')
                .and_then(|list| list.strip_suffix(']'))
                .expect("inline includes list")
                .split(',')
                .map(str::trim)
        });

    let mut setup = String::new();
    for name in ["sta.js", "assert.js"].into_iter().chain(includes) {
        setup.push_str(&blob(corpus, &format!("harness/{name}")));
        setup.push_str("\n;\n");
    }
    setup.push_str("lockdown();\nvoid 0;\n");
    setup
}

type Atoms = (Vec<u8>, Vec<u8>);

fn execute(setup: &Atoms, subject: &Atoms, d2: bool) -> Result<(DeliveryOutcome, Interp), String> {
    let mut vm = Interp::new();
    vm.set_slot_ceiling(1_000_000).unwrap();
    vm.set_chunk_ceiling(256 * 1024 * 1024).unwrap();
    vm.install_test262_host();
    vm.link_intrinsics(&parse_symbols(&setup.1));
    let boot = vm.run(&setup.0);
    if !boot.completed {
        return Err(format!("harness-halt {:?}", boot.halt));
    }
    let linked = vm
        .relink_native_delivery(&subject.0, &parse_symbols(&subject.1))
        .map_err(|error| format!("relink-error {error:?}"))?;
    let limits = DeliveryLimits {
        fuel: 1_000_000_000,
        max_output_records: 0,
        max_output_bytes: 0,
    };
    let code = Rc::from(linked);
    let result = if d2 {
        vm.run_combined_lookup_delivery_controlled(code, limits, DeliveryControl::default())
    } else {
        vm.run_combined_delivery_controlled(code, limits, DeliveryControl::default())
    };
    result
        .map(|outcome| (outcome, vm))
        .map_err(|error| format!("delivery-error {error:?}"))
}

fn delivery(setup: &Atoms, subject: &Atoms, d2: bool) -> Result<DeliveryOutcome, String> {
    execute(setup, subject, d2).map(|(outcome, _)| outcome)
}

fn classification(completion: DeliveryCompletion) -> &'static str {
    match completion {
        DeliveryCompletion::Return => "pass",
        DeliveryCompletion::Throw => "throw",
    }
}

#[test]
#[ignore = "requires the pinned local Test262 corpus; set IRONHORSE_TEST262_CORPUS"]
fn typed_array_object_test262_strict() {
    let corpus = std::env::var_os("IRONHORSE_TEST262_CORPUS").expect("IRONHORSE_TEST262_CORPUS");
    let corpus = Path::new(&corpus);
    let mut differences = Vec::new();
    let mut runnable = 0;
    for (suite, count) in SUITES {
        let dir = format!("test/built-ins/TypedArrayConstructors/{suite}/object-arg");
        let roster = git(corpus, &["ls-tree", "-r", "--name-only", REVISION, &dir]);
        let cases: Vec<_> = roster.lines().collect();
        assert_eq!(cases.len(), count, "{suite} roster");
        for path in cases {
            let name = path
                .strip_prefix("test/built-ins/TypedArrayConstructors/")
                .unwrap();
            assert!(name.ends_with(".js"), "{path}");
            let source = blob(corpus, path);
            let setup = harness(corpus, &source);
            let setup = match compile_atoms_goal(&setup, Goal::Script, false) {
                Ok(setup) => setup,
                Err(error) => {
                    println!("{name}\tharness-compile-error\t{error:?}");
                    continue;
                }
            };
            let subject = match compile_atoms_goal(&source, Goal::Script, true) {
                Ok(subject) => subject,
                Err(error) => {
                    println!("{name}\tsubject-compile-error\t{error:?}");
                    continue;
                }
            };
            let d1 = delivery(&setup, &subject, false);
            let d2 = delivery(&setup, &subject, true);
            match (&d1, &d2) {
                (Ok(d1), Ok(d2))
                    if d1.completion == d2.completion
                        && d1.outputs == d2.outputs
                        && d1.dispatched == d2.dispatched
                        && d1.receipt.raw <= d2.receipt.raw =>
                {
                    runnable += 1;
                    if d1.completion == DeliveryCompletion::Throw && !KNOWN_THROWS.contains(&name) {
                        differences.push(name.to_owned());
                    }
                    println!(
                        "{name}\t{}\t{}\t{}",
                        classification(d1.completion),
                        d1.receipt.raw,
                        d2.receipt.raw
                    );
                }
                (Err(d1), Err(d2)) if d1 == d2 => println!("{name}\t{d1}"),
                _ => {
                    println!("{name}\tdifference\tD1 {d1:?}\tD2 {d2:?}");
                    differences.push(name.to_owned());
                }
            }
        }
    }
    assert_eq!(
        runnable,
        SUITES.iter().map(|(_, count)| count).sum::<usize>(),
        "every pinned test must reach guest completion in both schedules"
    );
    assert!(
        differences.is_empty(),
        "D1/D2 differences or lost passes: {differences:?}"
    );
}

// A separate diagnostic run marks the next operation before it executes. The
// unmodified subjects above supply the conformance verdicts and fuel receipts.
fn marked_source(source: &str, own_methods: bool) -> String {
    let mut body = source.to_owned();
    for (text, phase) in [
        ("sample.valueOf = function", "assign-valueOf"),
        ("sample.toString = function", "assign-toString"),
        (
            "sample[Symbol.toPrimitive] = function",
            "assign-toPrimitive",
        ),
        (
            "ArrayIteratorPrototype.next = function",
            "replace-intrinsic-next",
        ),
        ("var other = $262.createRealm()", "create-realm"),
        ("var C = new other.Function()", "foreign-function"),
    ] {
        let evidence = match phase {
            "assign-valueOf" => {
                "Object.getOwnPropertyDescriptor(Object.prototype, 'valueOf').writable"
            }
            "replace-intrinsic-next" => {
                "Object.getOwnPropertyDescriptor(ArrayIteratorPrototype, 'next').writable"
            }
            "create-realm" => "typeof $262.createRealm",
            _ => "''",
        };
        let preparation = match (own_methods, phase) {
            (true, "assign-valueOf") => {
                "Object.defineProperty(sample, 'valueOf', { writable: true, configurable: true });"
            }
            (true, "assign-toString") => {
                "Object.defineProperty(sample, 'toString', { writable: true, configurable: true });"
            }
            _ => "",
        };
        body = body.replace(
            text,
            &format!("probePhase = '{phase}:' + ({evidence}); {preparation}\n{text}"),
        );
    }
    format!("var probePhase = 'start'; var probeCause; try {{\n{body}\n}} catch (error) {{ probeCause = probePhase + '|' + error.name + '|' + error.message; throw error; }}")
}

#[test]
#[ignore = "diagnostic companions to the pinned strict Test262 subjects"]
fn explain_typed_array_constructor_throws() {
    let corpus = std::env::var_os("IRONHORSE_TEST262_CORPUS").expect("IRONHORSE_TEST262_CORPUS");
    for name in KNOWN_THROWS {
        let source = blob(
            Path::new(&corpus),
            &format!("test/built-ins/TypedArrayConstructors/{name}"),
        );
        let setup =
            compile_atoms_goal(&harness(Path::new(&corpus), &source), Goal::Script, false).unwrap();
        let original = compile_atoms_goal(&source, Goal::Script, true).unwrap();
        let original_completion = delivery(&setup, &original, true).unwrap().completion;
        let properties = name.contains("/throws-setting-obj-");
        let cause_prefix = if properties {
            "assign-valueOf:false|TypeError|set valueOf: not writable"
        } else if name.ends_with("/proto-from-ctor-realm.js") {
            "create-realm:undefined|TypeError|call: not a function"
        } else {
            assert!(name.ends_with("/iterated-array-with-modified-array-iterator.js"));
            "replace-intrinsic-next:false|TypeError|set next: not writable"
        };
        for own_methods in [false, true] {
            if own_methods && !properties {
                continue;
            }
            let subject =
                compile_atoms_goal(&marked_source(&source, own_methods), Goal::Script, true)
                    .unwrap();
            let inspect = |d2| {
                let (outcome, vm) = execute(&setup, &subject, d2).unwrap();
                (outcome.completion, vm.global_string("probeCause"))
            };
            let result = inspect(false);
            assert_eq!(result, inspect(true), "{name}");
            if own_methods {
                assert_eq!(result, (DeliveryCompletion::Return, None), "{name}");
            } else {
                assert_eq!(result.0, original_completion, "marker changed {name}");
                if result.0 == DeliveryCompletion::Throw {
                    assert!(
                        result
                            .1
                            .as_deref()
                            .is_some_and(|message| message.starts_with(cause_prefix)),
                        "{name}: {result:?}"
                    );
                }
            }
            println!("{name}\t{own_methods}\t{result:?}");
        }
    }
}
