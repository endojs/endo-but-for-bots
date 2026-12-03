use pigiron::{
    heap::{Heap, ObjectKind, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::StoreGroup,
    vm::{evaluate, DeliveryProgress, Evaluation, GuestError},
};

pub(crate) enum Outcome<'a> {
    Value(Value),
    Array(&'a [Value]),
    Abrupt(GuestError),
}

pub(crate) fn check(
    group: &mut impl StoreGroup,
    profile: ScriptProfile,
    source: &str,
    expected: Outcome<'_>,
) {
    let artifact = compile_artifact_for_profile(source, profile)
        .unwrap_or_else(|error| panic!("{error:?}: {source}"));
    install_for_profile(group, 1, &artifact, profile).unwrap();
    let (progress, observed) = evaluate(group, 1, source, 1_000_000).unwrap();
    assert!(
        matches!(progress, DeliveryProgress::Quiescent { .. }),
        "{progress:?}: {source}"
    );
    match (expected, observed) {
        (Outcome::Abrupt(expected), Some(Evaluation::Abrupt(observed))) => {
            assert_eq!(observed, expected, "{source}");
        }
        (Outcome::Value(expected), Some(Evaluation::Completed(observed))) => {
            assert_eq!(observed, expected, "{source}");
        }
        (Outcome::Array(expected), Some(Evaluation::Completed(Value::Object(array)))) => {
            let mut heap = Heap::new(group);
            let read = |heap: &mut Heap<'_, _>, key: &str| {
                heap.get_property(array, &key.encode_utf16().collect::<Vec<_>>())
                    .unwrap()
            };
            assert_eq!(heap.kind(array).unwrap(), ObjectKind::Array, "{source}");
            assert_eq!(
                read(&mut heap, "length"),
                Value::Number(expected.len() as f64),
                "{source}"
            );
            for (index, value) in expected.iter().enumerate() {
                assert_eq!(
                    &read(&mut heap, &index.to_string()),
                    value,
                    "index {index}: {source}"
                );
            }
        }
        (_, observed) => panic!("unexpected completion {observed:?}: {source}"),
    }
}
