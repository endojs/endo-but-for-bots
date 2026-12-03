//! Native SQLite observations of JSON.parse validation and delivery rollback.
#![forbid(unsafe_code)]
#![cfg(all(
    feature = "conformance-cli",
    feature = "native-sqlite",
    not(target_arch = "wasm32")
))]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{NextHead, PointKey, Publication, Space, StoreGroup},
    vm::{create_json_compartment, evaluate, DeliveryProgress, Evaluation},
};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const GRANT: u64 = 4_000_000;
const REVISION: &str = "admitted";

fn admit(store: &SqliteStore, sources: &[&str]) {
    let mut group = store.begin(None).unwrap();
    create_json_compartment(&mut group, 1, &[]).unwrap();
    for source in sources {
        let profile = ScriptProfile::Json61;
        let artifact = compile_artifact_for_profile(source, profile).unwrap();
        install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    }
    assert!(matches!(
        group.commit(
            NextHead {
                revision: REVISION.into(),
                format_version: "61".into(),
                consumer: vec![],
            },
            &[]
        ),
        Publication::Committed(_)
    ));
}

fn writes_property(key: &PointKey, name: &str) -> bool {
    const STRING_PROPERTY: u8 = 2;
    let suffix: Vec<_> = name.encode_utf16().flat_map(u16::to_be_bytes).collect();
    key.space == Space::Heap
        && key.key.first() == Some(&STRING_PROPERTY)
        && key.key.get(9..) == Some(suffix.as_slice())
}

fn parse_source(input: &str, succeeds: bool) -> String {
    let expected = if succeeds {
        "coercions === 1 && revivals > 0 && !caught && value.length === 64"
    } else {
        "coercions === 1 && revivals === 0 && caught"
    };
    format!(
        r#"
        let coercions = 0;
        let revivals = 0;
        let caught = false;
        let value;
        const input = {{toString() {{ coercions++; return '{input}'; }}}};
        try {{
            value = JSON.parse(input, function (key, next) {{
                revivals++;
                return next;
            }});
        }} catch (error) {{
            caught = error instanceof SyntaxError;
        }}
        {expected};
        "#
    )
}

// req: JSON-PARSE-1, JSON-REVIVER-1
#[test]
fn invalid_trailing_token_produces_no_json_heap_writes() {
    let fixture = cold::Fixture::new();
    let store = SqliteStore::open(fixture.path()).unwrap();
    let entries = vec![r#"{"jsonPayload":[1,2,3]}"#; 64].join(",");
    let valid = format!("[{entries}]");
    let sources = [
        parse_source("?", false),
        parse_source("[]?", false),
        parse_source(&format!("{valid}?"), false),
        parse_source(&valid, true),
    ];
    admit(&store, &sources.each_ref().map(String::as_str));

    let writes = sources.map(|source| {
        // Start every observation at the same committed allocation counter.
        let mut group = cold::Observed::new(store.begin(Some(REVISION)).unwrap());
        let outcome = evaluate(&mut group, 1, &source, GRANT).unwrap();
        assert!(
            matches!(
                outcome,
                (
                    DeliveryProgress::Quiescent { .. },
                    Some(Evaluation::Completed(Value::Bool(true)))
                )
            ),
            "{outcome:?}"
        );
        group
            .trace
            .writes
            .into_iter()
            .filter(|(key, _)| matches!(key.space, Space::Heap | Space::Allocation))
            .collect::<Vec<_>>()
    });
    // The first character is already invalid in the control, so there are no
    // JSON containers to allocate. The VM's own coercion and exception work is
    // present in all three malformed cases.
    assert!(!writes[0].is_empty());
    assert_eq!(
        writes[0], writes[1],
        "empty array followed by invalid input"
    );
    assert_eq!(
        writes[0], writes[2],
        "long prefix followed by invalid input"
    );
    assert!(writes[3].len() > writes[0].len());
    assert!(writes[3]
        .iter()
        .any(|(key, width)| width.is_some() && writes_property(key, "jsonPayload")));
}

// req: JSON-PARSE-1, JSON-WORK-1
#[test]
fn fuel_stop_during_late_json_property_write_discards_earlier_heap_writes() {
    let fixture = cold::Fixture::new();
    let store = SqliteStore::open(fixture.path()).unwrap();
    let entries = vec![r#"{"prefix":[1,2,3]}"#; 16].join(",");
    let source = format!(r#"JSON.parse('{{"first":[{entries}],"last":42}}');"#);
    admit(&store, &[&source]);
    let before = store.snapshot().unwrap();

    let writes_last = |grant| {
        let mut group = cold::Observed::new(store.begin(Some(REVISION)).unwrap());
        evaluate(&mut group, 1, &source, grant).unwrap();
        group
            .trace
            .writes
            .iter()
            .any(|(key, width)| width.is_some() && writes_property(key, "last"))
    };
    assert!(writes_last(GRANT));
    let mut low = 0;
    let mut high = GRANT;
    // Find the first grant that allows staging the final property. Derive the
    // boundary from the observed point write so later VM work cannot hide a
    // stop after materialization.
    while high - low > 1 {
        let mid = low + (high - low) / 2;
        if writes_last(mid) {
            high = mid;
        } else {
            low = mid;
        }
    }

    let mut group = cold::Observed::new(store.begin(Some(REVISION)).unwrap());
    let counter = PointKey {
        space: Space::Allocation,
        key: b"object".to_vec(),
    };
    let allocation = group.read(std::slice::from_ref(&counter)).unwrap();
    let outcome = evaluate(&mut group, 1, &source, low).unwrap();
    assert!(
        matches!(outcome, (DeliveryProgress::FuelExhausted { fuel }, None)
            if fuel.consumed == low && fuel.remaining == 0),
        "{outcome:?}"
    );
    let staged: Vec<_> = group
        .trace
        .writes
        .iter()
        .filter(|(key, width)| width.is_some() && writes_property(key, "prefix"))
        .map(|(key, _)| key.clone())
        .collect();
    assert_eq!(staged.len(), 16);
    assert!(!group
        .trace
        .writes
        .iter()
        .any(|(key, _)| writes_property(key, "last")));
    assert!(group.read(&staged).unwrap().iter().all(Option::is_none));
    assert_eq!(group.read(&[counter]).unwrap(), allocation);
    group.discard().unwrap();
    assert_eq!(store.snapshot().unwrap(), before);

    let mut retry = cold::Observed::new(store.begin(Some(REVISION)).unwrap());
    let outcome = evaluate(&mut retry, 1, &source, GRANT).unwrap();
    assert!(
        matches!(
            outcome,
            (
                DeliveryProgress::Quiescent { .. },
                Some(Evaluation::Completed(Value::Object(_)))
            )
        ),
        "{outcome:?}"
    );
    assert!(retry.read(&staged).unwrap().iter().all(Option::is_some));
}
