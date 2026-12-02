#![forbid(unsafe_code)]

use pigiron::artifact::{
    compile_literal, compile_literal_with_binding, verify_literal, ExecutionOutcome,
    LiteralAdmission,
};

// AOT-FORMAT-1, AOT-VERIFY-1, AOT-GATES-1, METER-BOUNDARY-1
#[test]
fn golden_binding_and_budget() {
    let (bytes, binding) = compile_literal_with_binding("1;").unwrap();
    assert_eq!(bytes.len(), 119);
    let program = verify_literal(&bytes).unwrap();
    assert_eq!(
        program.artifact_identity(),
        "30da0555f9bbd11b2ab1fa89158a78a63a9351079d0476837e4a84fec81203d5"
    );
    let mut grants = LiteralAdmission::default();
    assert!(grants.admit("1;", &program).is_err());
    grants.grant(&binding);
    assert_eq!(
        grants.execute("1;", &program, 2).unwrap().outcome,
        ExecutionOutcome::Normal(1.0)
    );
    for (budget, expected_offset) in [(0, 0), (1, 5)] {
        let run = grants.execute("1;", &program, budget).unwrap();
        assert_eq!(run.consumed, budget);
        assert_eq!(
            run.outcome,
            ExecutionOutcome::FuelExhausted {
                offset: expected_offset
            }
        );
    }
    let mut forged = bytes.clone();
    forged[65..73].copy_from_slice(&2f64.to_le_bytes());
    assert!(grants
        .admit("1;", &verify_literal(&forged).unwrap())
        .is_err());
    assert!(grants.admit("2;", &program).is_err());
    for i in [8, 20, 56, 64, 95, 113, 114, 118] {
        let mut changed = bytes.clone();
        changed[i] = 0xff;
        assert!(verify_literal(&changed).is_err(), "mutation at byte {i}");
    }
    for end in 0..bytes.len() {
        assert!(verify_literal(&bytes[..end]).is_err());
    }
    assert!(compile_literal("10;").is_err());
}

// LANG-PROFILE-1: the early error depends on the unqualified reference, including its escapes.
#[test]
fn strict_delete_identifier_spellings() {
    use pigiron::artifact::CompileError;
    use pigiron::syntax::{classify_script, ParseStatus};
    for source in [
        "delete π;",
        r"delete ((\u0061));",
        r"delete (\u{10400});",
        "delete a\u{301};",
    ] {
        assert_eq!(
            compile_literal(source),
            Err(CompileError::SyntaxError),
            "{source}"
        );
    }
    for source in ["delete π.x;", r"delete (\u0061)();", r#"delete "\u0061";"#] {
        assert_eq!(
            classify_script(source),
            ParseStatus::ValidSubset,
            "{source}"
        );
    }
    assert_eq!(classify_script(r"delete \u0030;"), ParseStatus::Unsupported);
}
