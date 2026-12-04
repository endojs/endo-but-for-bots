use rusqlite::StatementStatus;

use super::*;

fn nz(word: u64) -> NonZeroU64 {
    NonZeroU64::new(word).unwrap()
}

fn cell(owner: u64, clearing_input: u64, ordinal: u64) -> Cell {
    Cell {
        owner: nz(owner),
        order: Order {
            clearing_input: nz(clearing_input),
            ordinal: nz(ordinal),
        },
    }
}

fn ready<T>(step: EligibilityStep<T>) -> T {
    assert_eq!(step.work, SqliteEligibilityDiagnostic::SEEK_ALLOWANCE);
    let EligibilityProgress::Ready(result) = step.outcome.unwrap() else {
        panic!("expected funded query");
    };
    result
}

#[test]
fn vat_admission_and_owner_resume_follow_sealed_removals_and_cutoff() {
    let first = cell(2, 3, 250);
    let other = cell(1, 4, 1);
    let skipped = cell(2, 4, 2);
    let last = cell(2, 4, u64::MAX);
    let source = DiagnosticEligibilitySource::new(last.order);
    let mut index = SqliteEligibilityDiagnostic::from_supplied_cells(
        &source,
        [last, skipped, other, first].map(Ok),
    )
    .unwrap();
    let allowance = SqliteEligibilityDiagnostic::SEEK_ALLOWANCE;
    let job = ready(index.start_diagnostic_job(&source, nz(3), allowance)).unwrap();
    assert_eq!(job.owner(), first.owner);
    let (selected, job) = ready(index.next_diagnostic_cell(&source, &job, allowance)).unwrap();
    assert_eq!(selected, first);
    index.remove(&source, &[first, skipped]).unwrap();

    assert_eq!(index.seek_vat(last.order).unwrap(), Some(other));
    let (selected, job) = ready(index.next_diagnostic_cell(&source, &job, allowance)).unwrap();
    assert_eq!(selected, last);
    assert!(ready(index.next_diagnostic_cell(&source, &job, allowance)).is_none());
    assert_eq!(index.seek_vat(Order::end_of(nz(3))).unwrap(), None);
    assert_eq!(
        index
            .seek_owner(OwnerRange {
                owner: nz(2),
                after: Some(first.order),
                through: skipped.order,
            })
            .unwrap(),
        None
    );
}

#[test]
fn failed_evidence_and_edits_cannot_create_an_exhaustion_claim() {
    let first = cell(1, 1, 1);
    let duplicate = cell(2, 2, 1);
    let late = cell(3, 3, 2);
    let source = DiagnosticEligibilitySource::new(Order::end_of(nz(2)));
    for cells in [
        vec![Ok(first), Ok(duplicate)],
        vec![Ok(first), Ok(late)],
        vec![Ok(first), Err(corrupt("incomplete evidence"))],
    ] {
        let error = SqliteEligibilityDiagnostic::from_supplied_cells(&source, cells)
            .err()
            .unwrap();
        assert_eq!(error.kind, StoreErrorKind::Corrupt);
    }

    let mut index = SqliteEligibilityDiagnostic::from_supplied_cells(&source, [Ok(first)]).unwrap();
    let second = SqliteEligibilityDiagnostic::from_supplied_cells(&source, [Ok(first)]).unwrap();
    let same_boundary = DiagnosticEligibilitySource::new(Order::end_of(nz(2)));
    let allowance = SqliteEligibilityDiagnostic::SEEK_ALLOWANCE;
    let job = ready(index.start_diagnostic_job(&source, nz(1), allowance)).unwrap();
    for step in [
        index.next_diagnostic_cell(&same_boundary, &job, allowance),
        second.next_diagnostic_cell(&source, &job, allowance),
    ] {
        assert_eq!(step.work, allowance);
        assert_eq!(step.outcome.err().unwrap().kind, StoreErrorKind::Stale);
    }
    let short = index.next_diagnostic_cell(
        &source,
        &job,
        Budget {
            logical_bytes: allowance.logical_bytes - 1,
            ..allowance
        },
    );
    assert_eq!(short.work, Work::default());
    assert!(matches!(
        short.outcome.unwrap(),
        EligibilityProgress::Deferred
    ));

    assert_eq!(
        index.remove(&source, &[first, duplicate]).unwrap_err().kind,
        StoreErrorKind::Corrupt
    );
    assert_eq!(index.seek_vat(source.through).unwrap(), Some(first));
    let (selected, _) = ready(index.next_diagnostic_cell(&source, &job, allowance)).unwrap();
    assert_eq!(selected, first);

    source.invalidate();
    let failed = index.next_diagnostic_cell(&source, &job, allowance);
    assert_eq!(failed.work, allowance);
    assert_eq!(failed.outcome.err().unwrap().kind, StoreErrorKind::Stale);
}

#[test]
fn sqlite_successors_use_key_bounds_across_unrelated_and_removed_rows() {
    let small = assert_indexed_successors(1024);
    assert_eq!(assert_indexed_successors(1_000_000), small);
}

fn assert_indexed_successors(unrelated_count: u64) -> [i32; 4] {
    let source = DiagnosticEligibilitySource::new(Order::end_of(nz(25)));
    let start = cell(1, 1, 1);
    let end = cell(1, 21, u64::MAX);
    let late = cell(u64::MAX, 25, u64::MAX - 1);
    let removed: Vec<_> = (2..=1024).map(|id| cell(1, 4, id)).collect();
    let unrelated = (1025..1025 + unrelated_count).map(|id| cell(2, 20, id));
    let evidence = [start, end, late]
        .into_iter()
        .chain(removed.iter().copied())
        .chain(unrelated);
    let mut index =
        SqliteEligibilityDiagnostic::from_supplied_cells(&source, evidence.map(Ok)).unwrap();
    index.remove(&source, &removed).unwrap();

    let mut statement = index.connection.prepare(OWNER_RESUME).unwrap();
    let owner = start.owner.get().to_be_bytes();
    let initial = start.order.encode();
    let upper = source.through.encode();
    assert_eq!(
        decode(statement.query_row(params![owner, initial, upper], read_row)).unwrap(),
        Some(end)
    );
    let resumed = statement.reset_status(StatementStatus::VmStep);
    assert_eq!(
        decode(statement.query_row(params![owner, end.order.encode(), upper], read_row)).unwrap(),
        None
    );
    assert_eq!(statement.get_status(StatementStatus::FullscanStep), 0);
    assert_eq!(statement.get_status(StatementStatus::Sort), 0);
    let terminal = statement.get_status(StatementStatus::VmStep);

    let mut statement = index.connection.prepare(OWNER_FIRST).unwrap();
    assert_eq!(
        decode(statement.query_row(params![late.owner.get().to_be_bytes(), upper], read_row))
            .unwrap(),
        Some(late)
    );
    assert_eq!(statement.get_status(StatementStatus::FullscanStep), 0);
    assert_eq!(statement.get_status(StatementStatus::Sort), 0);
    let first = statement.get_status(StatementStatus::VmStep);
    let mut vat = index.connection.prepare(VAT_FIRST).unwrap();
    assert_eq!(
        decode(vat.query_row([upper], read_row)).unwrap(),
        Some(start)
    );
    assert_eq!(vat.get_status(StatementStatus::FullscanStep), 0);
    assert_eq!(vat.get_status(StatementStatus::Sort), 0);
    let measured = [
        vat.get_status(StatementStatus::VmStep),
        first,
        resumed,
        terminal,
    ];
    assert!(measured.iter().all(|steps| *steps > 0));

    let mut control = index
        .connection
        .prepare(
            "SELECT ordering, owner FROM eligible WHERE substr(owner, 1, 8) = ?1
             AND ordering <= ?2 ORDER BY ordering LIMIT 1",
        )
        .unwrap();
    assert_eq!(
        decode(control.query_row(params![late.owner.get().to_be_bytes(), upper], read_row))
            .unwrap(),
        Some(late)
    );
    let scan = control.get_status(StatementStatus::VmStep) as u64;
    assert!(scan > unrelated_count);
    println!(
        "eligibility: {unrelated_count} unrelated; vat/owner/resume/end {measured:?}; scan {scan}"
    );

    let vat_plan: String = index
        .connection
        .query_row(&format!("EXPLAIN QUERY PLAN {VAT_FIRST}"), [upper], |row| {
            row.get(3)
        })
        .unwrap();
    assert!(vat_plan.contains("USING PRIMARY KEY"), "{vat_plan}");
    let owner_plan: String = index
        .connection
        .query_row(
            &format!("EXPLAIN QUERY PLAN {OWNER_RESUME}"),
            params![owner, initial, upper],
            |row| row.get(3),
        )
        .unwrap();
    assert!(
        owner_plan.contains("USING COVERING INDEX eligible_by_owner"),
        "{owner_plan}"
    );
    measured
}
