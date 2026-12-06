#![forbid(unsafe_code)]

use ironhorse_262::frontmatter::{self, Frontmatter};
use ironhorse_compile::{compile_atoms_goal, parser::ParseErrorKind, Goal};
use ironhorse_vm::{
    parse_symbols, DeliveryCompletion, DeliveryControl, DeliveryError, DeliveryLimits,
    DeliveryOutcome, Halt, Interp,
};
use std::{cell::RefCell, collections::BTreeMap, path::Path, process::Command, rc::Rc};

type Atoms = (Vec<u8>, Vec<u8>);
const DISPATCH_LIMIT: u64 = 250_000;

fn git(corpus: &Path, args: &[&str]) -> String {
    let result = Command::new("git")
        .arg("-C")
        .arg(corpus)
        .args(args)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout).unwrap()
}

struct Corpus<'a> {
    root: &'a Path,
    pin: &'a str,
    harness: RefCell<BTreeMap<String, String>>,
}

impl Corpus<'_> {
    fn blob(&self, object: &str) -> String {
        git(self.root, &["cat-file", "blob", object])
    }

    fn roster(&self) -> BTreeMap<String, String> {
        const DIRS: [&str; 7] = [
            "test/language/expressions/property-accessors",
            "test/language/expressions/assignment",
            "test/language/expressions/delete",
            "test/language/expressions/object",
            "test/language/expressions/super",
            "test/built-ins/Reflect/set",
            "test/built-ins/Reflect/defineProperty",
        ];
        let mut roster = BTreeMap::new();
        for dir in DIRS {
            for row in git(self.root, &["ls-tree", self.pin, &format!("{dir}/")]).lines() {
                let (header, path) = row.split_once('\t').unwrap();
                let mut fields = header.split_whitespace();
                let _mode = fields.next().unwrap();
                let kind = fields.next().unwrap();
                let oid = fields.next().unwrap();
                if kind != "blob" || !path.ends_with(".js") {
                    continue;
                }
                let name = path.rsplit('/').next().unwrap();
                if (dir.ends_with("/object") && !name.contains("computed"))
                    || (dir.ends_with("/super") && !name.starts_with("prop-expr-"))
                {
                    continue;
                }
                assert!(roster.insert(path.into(), oid.into()).is_none());
            }
        }
        roster
    }

    fn setup(&self, meta: &Frontmatter) -> String {
        let mut source = String::new();
        let mut harness = self.harness.borrow_mut();
        for include in ["sta.js", "assert.js"]
            .into_iter()
            .chain(meta.includes.iter().map(String::as_str))
        {
            let blob = harness
                .entry(include.to_owned())
                .or_insert_with(|| self.blob(&format!("{}:harness/{include}", self.pin)));
            source.push_str(blob);
            source.push_str("\n;\n");
        }
        source.push_str("void 0;\n");
        source
    }
}

fn prepare(setup: &Atoms, lockdown: Option<&Atoms>) -> Result<Interp, String> {
    let mut vm = Interp::new();
    vm.set_slot_ceiling(1_000_000).unwrap();
    vm.set_chunk_ceiling(256 * 1024 * 1024).unwrap();
    vm.install_test262_host();
    vm.link_intrinsics(&parse_symbols(&setup.1));
    let harness = vm.run_bounded(&setup.0, DISPATCH_LIMIT);
    if !harness.completed {
        return Err(format!("harness-execution: {:?}", harness.halt));
    }
    if let Some(lockdown) = lockdown {
        let code = link(&mut vm, lockdown).map_err(|error| format!("lockdown-relink: {error}"))?;
        let outcome = vm.run_bounded(&code, DISPATCH_LIMIT);
        if !outcome.completed {
            return Err(format!("lockdown-execution: {:?}", outcome.halt));
        }
    }
    Ok(vm)
}

fn link(vm: &mut Interp, subject: &Atoms) -> Result<Vec<u8>, String> {
    vm.relink_native_delivery(&subject.0, &parse_symbols(&subject.1))
        .map_err(|error| format!("{error:?}"))
}

fn deliver(vm: &mut Interp, code: &[u8]) -> Result<DeliveryOutcome, DeliveryError> {
    vm.run_combined_lookup_delivery_controlled(
        Rc::from(code),
        DeliveryLimits {
            fuel: 1_000_000_000,
            max_output_records: 0,
            max_output_bytes: 0,
        },
        DeliveryControl {
            max_dispatches: Some(DISPATCH_LIMIT),
            ..DeliveryControl::default()
        },
    )
}

fn diagnose(setup: &Atoms, lockdown: Option<&Atoms>, subject: &Atoms) -> Result<String, String> {
    let mut vm = prepare(setup, lockdown)?;
    let code = link(&mut vm, subject)?;
    let result = vm.run_bounded(&code, DISPATCH_LIMIT);
    Ok(if result.completed {
        "returned".into()
    } else if let Some(rendered) = result.halt.thrown_rendering() {
        format!("throw: {rendered}")
    } else {
        format!("halt: {:?}", result.halt)
    })
}

fn output(
    path: &str,
    oid: &str,
    meta: &Frontmatter,
    category: &str,
    outcome: Option<&DeliveryOutcome>,
    detail: &str,
    unlocked: &str,
) {
    let negative = meta.negative.as_ref().map_or("-".into(), |negative| {
        format!("{}/{}", negative.phase, negative.ty)
    });
    let metrics = outcome.map_or(
        [
            "-".to_string(),
            "-".to_string(),
            "-".to_string(),
            "-".to_string(),
            "-".to_string(),
        ],
        |o| {
            [
                o.receipt.raw.to_string(),
                o.receipt.whole.to_string(),
                o.gross_raw.to_string(),
                o.dispatched.to_string(),
                o.outputs.len().to_string(),
            ]
        },
    );
    println!(
        "{path}\t{oid}\t{}\t{negative}\t{}\t{category}\t{}\t{detail:?}\t{unlocked:?}",
        meta.flags.join(","),
        meta.includes.join(","),
        metrics.join("\t")
    );
}

fn classify_case(corpus: &Corpus<'_>, lockdown: &Atoms, path: &str, oid: &str) {
    let source = corpus.blob(oid);
    let meta = frontmatter::parse(&source);
    let record =
        |category: &str, outcome: Option<&DeliveryOutcome>, detail: &str, unlocked: &str| {
            output(path, oid, &meta, category, outcome, detail, unlocked);
        };
    if !meta.present {
        record(
            "metadata-error",
            None,
            "missing or malformed Test262 frontmatter",
            "",
        );
        return;
    }
    if let Some(flag) = meta
        .flags
        .iter()
        .find(|flag| matches!(flag.as_str(), "noStrict" | "raw" | "module" | "async"))
    {
        record("excluded-mode", None, flag, "");
        return;
    }
    let setup = match compile_atoms_goal(&corpus.setup(&meta), Goal::Script, false) {
        Ok(atoms) => atoms,
        Err(error) => {
            record("harness-compile-error", None, &format!("{error:?}"), "");
            return;
        }
    };
    let mut vm = match prepare(&setup, Some(lockdown)) {
        Ok(vm) => vm,
        Err(error) => {
            record("setup-error", None, &error, "");
            return;
        }
    };
    let subject = match compile_atoms_goal(&source, Goal::Script, true) {
        Ok(atoms) => atoms,
        Err(error) => {
            let expected = meta
                .negative
                .as_ref()
                .is_some_and(|n| n.phase == "parse" && n.ty == "SyntaxError");
            let category = match error.kind {
                ParseErrorKind::Syntax | ParseErrorKind::Lex(_) if expected => {
                    "expected-parse-error"
                }
                ParseErrorKind::Unsupported => "unsupported-compile",
                _ => "subject-compile-error",
            };
            record(category, None, &format!("{error:?}"), "");
            return;
        }
    };
    if meta.negative.as_ref().is_some_and(|n| n.phase != "runtime") {
        record(
            "negative-compiled",
            None,
            "expected early error, subject withheld",
            "",
        );
        return;
    }
    let code = match link(&mut vm, &subject) {
        Ok(code) => code,
        Err(error) => {
            record("subject-relink-error", None, &error, "");
            return;
        }
    };
    let outcome = match deliver(&mut vm, &code) {
        Ok(outcome) => outcome,
        Err(error) => {
            let category = match &error {
                DeliveryError::UnchangedAdmission(_) | DeliveryError::Admission(_) => {
                    "native-admission-error"
                }
                DeliveryError::Operational(Halt::NotImplemented(_)) => {
                    "native-unsupported-after-dispatch"
                }
                _ => "native-delivery-error",
            };
            record(category, None, &format!("{error:?}"), "");
            return;
        }
    };
    match outcome.completion {
        DeliveryCompletion::Return => {
            record(
                if meta.negative.is_none() {
                    "pass"
                } else {
                    "unexpected-return"
                },
                Some(&outcome),
                "",
                "",
            );
        }
        DeliveryCompletion::Throw => {
            // Native receipts expose Throw but not the thrown value. Report type
            // evidence separately, replaying the same source unarmed from fresh setup.
            let detail = diagnose(&setup, Some(lockdown), &subject).unwrap_or_else(|e| e);
            let expected = meta.negative.as_ref().map(|n| n.ty.as_str());
            let category = if let Some(ty) = expected {
                let thrown = detail.strip_prefix("throw: ").unwrap_or_default();
                if thrown == ty || thrown.starts_with(&format!("{ty}:")) {
                    "expected-runtime-throw-diagnostic-match"
                } else {
                    "unexpected-runtime-throw-diagnostic"
                }
            } else {
                "unexpected-throw"
            };
            let unlocked = if expected.is_none() {
                diagnose(&setup, None, &subject).unwrap_or_else(|e| e)
            } else {
                String::new()
            };
            record(category, Some(&outcome), &detail, &unlocked);
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let corpus = Corpus {
        root: Path::new(&args[1]),
        pin: &args[2],
        harness: RefCell::default(),
    };
    let lockdown = compile_atoms_goal("lockdown(); void 0;", Goal::Script, false).unwrap();
    let setup = compile_atoms_goal("void 0;", Goal::Script, false).unwrap();
    let mut vm = prepare(&setup, Some(&lockdown)).unwrap();
    let witness = compile_atoms_goal(
        "if (!Object.isFrozen(Object.prototype) || (function () { return this; })() !== undefined) throw 1;",
        Goal::Script, true,
    ).unwrap();
    let code = link(&mut vm, &witness).unwrap();
    let control = deliver(&mut vm, &code).unwrap();
    assert_eq!(control.completion, DeliveryCompletion::Return);
    eprintln!("Strict + native lockdown sanity: {control:?}");

    let roster = corpus.roster();
    assert_eq!(roster.len(), 300, "complete pinned roster");
    eprintln!("Roster: {}", roster.len());
    println!("path\tblob\tflags\tnegative\tincludes\tclassification\traw\twhole\tgross_raw\tdispatched\toutputs\tdiagnostic\tunlocked_diagnostic");
    for (path, oid) in roster {
        classify_case(&corpus, &lockdown, &path, &oid);
    }
}
