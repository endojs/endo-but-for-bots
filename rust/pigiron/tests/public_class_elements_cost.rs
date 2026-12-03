//! Delivery cutoff and selected-point validation for public class elements.

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{
        Change, MemoryStore, NextHead, Output, PointKey, Publication, Store, StoreError,
        StoreErrorKind, StoreGroup, PUBLIC_CLASS_ELEMENTS_FORMAT,
    },
    vm::{create_public_class_elements_compartment, run_delivery, DeliveryProgress, Endowment},
};

const PROFILE: ScriptProfile = ScriptProfile::PublicClassElements;
const BUDGET: u64 = 1_000_000;
const FIELD: &[u8] = b"script-class-field-key/";
const ORIGIN: &[u8] = b"script-class-element-arrow/";
const TARGET: &[u8] = b"script-arrow-new-target/";
const SEED: &str = "
    let escaped, trace = 0;
    function key(name) { trace++; return name; }
    function fail() { throw 5; }
";
const RUN: &str = "
    try {
        (class { [key('abandoned')]; [fail()]() {} });
    } catch (error) { if (error === 5) trace++; }
    try {
        (class {
            [key('instance')] = 4;
            arrow = () => super.value;
            static [key('already')] = 8;
            static {
                escaped = this;
                Object.setPrototypeOf(this.prototype, { value: 9 });
                new this();
                throw 7;
            }
            static [key('pending')] = 255;
        });
    } catch (error) { if (error === 7) trace++; }
    const result = new escaped();
    emit(new Uint8Array([trace, escaped.already, result.instance, result.arrow(),
        !('pending' in escaped)]));
";

struct Observed<G> {
    group: G,
    failure: Option<usize>,
    changes: Vec<Change>,
    field_reads: usize,
    outputs: Vec<u8>,
}

impl<G> Observed<G> {
    fn new(group: G, failure: Option<usize>) -> Self {
        Self {
            group,
            failure,
            changes: Vec::new(),
            field_reads: 0,
            outputs: Vec::new(),
        }
    }
}

impl<G: StoreGroup> StoreGroup for Observed<G> {
    fn checkpoint_format(&self) -> &str {
        self.group.checkpoint_format()
    }
    fn fail_group(&mut self) {
        self.group.fail_group();
    }
    fn stage_group(&mut self, changes: &[Change]) -> Result<(), StoreError> {
        self.group.stage_group(changes)
    }
    fn begin_delivery(&mut self) -> Result<(), StoreError> {
        self.group.begin_delivery()
    }
    fn finish_delivery(&mut self) -> Result<(), StoreError> {
        self.group.finish_delivery()
    }
    fn discard_delivery(&mut self) -> Result<(), StoreError> {
        self.group.discard_delivery()
    }
    fn discard(self) -> Result<(), StoreError> {
        self.group.discard()
    }
    fn commit(self, next: NextHead, retire: &[String]) -> Publication {
        self.group.commit(next, retire)
    }
    fn read(&mut self, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
        assert!(keys.iter().all(|key| !key.key.starts_with(FIELD)));
        self.group.read(keys)
    }
    fn read_bounded(
        &mut self,
        key: &PointKey,
        width: usize,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        if key.key.starts_with(FIELD) {
            assert_eq!(width, 131_073);
            self.field_reads += 1;
        }
        self.group.read_bounded(key, width)
    }
    fn stage(&mut self, changes: &[Change], outputs: &[Output]) -> Result<(), StoreError> {
        for change in changes {
            let key = match change {
                Change::Put(key, _) | Change::Delete(key) => key,
            };
            if [FIELD, ORIGIN, TARGET]
                .iter()
                .any(|prefix| key.key.starts_with(prefix))
            {
                self.changes.push(change.clone());
                if self.failure == Some(self.changes.len()) {
                    return Err(StoreError {
                        kind: StoreErrorKind::Storage,
                        diagnostic: "injected class element point".into(),
                    });
                }
            }
        }
        self.group.stage(changes, outputs)?;
        self.outputs.extend(
            outputs
                .iter()
                .flat_map(|output| output.payload.iter().copied()),
        );
        Ok(())
    }
}

fn publish(group: impl StoreGroup, revision: &str) {
    let publication = group.commit(
        NextHead {
            revision: revision.into(),
            format_version: PUBLIC_CLASS_ELEMENTS_FORMAT.into(),
            consumer: Vec::new(),
        },
        &[],
    );
    assert!(
        matches!(publication, Publication::Committed(_)),
        "{publication:?}"
    );
}

fn setup(sources: &[&str]) -> MemoryStore {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_public_class_elements_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 81,
        }],
    )
    .unwrap();
    for source in sources {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    publish(group, "installed");
    store
}

#[test]
fn point_staging_and_cleanup_are_atomic_at_every_cutoff() {
    let store = setup(&[SEED, RUN]);
    let mut setup = store.begin(Some("installed")).unwrap();
    assert!(matches!(
        run_delivery(&mut setup, 1, SEED, BUDGET).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    publish(setup, "seeded");
    let head = store.snapshot().unwrap().unwrap();
    let mut control = Observed::new(store.begin(Some("seeded")).unwrap(), None);
    let DeliveryProgress::Quiescent { fuel } = run_delivery(&mut control, 1, RUN, BUDGET).unwrap()
    else {
        panic!("control did not finish");
    };
    assert_eq!(fuel.schedule, "pigiron-script-work-37");
    assert_eq!(control.outputs, [6, 8, 4, 9, 1]);
    assert_eq!(control.field_reads, 3);
    assert_eq!(control.changes.len(), 9);
    control.discard().unwrap();

    let mut short = Observed::new(store.begin(Some("seeded")).unwrap(), None);
    assert!(matches!(
        run_delivery(&mut short, 1, RUN, fuel.consumed - 1).unwrap(),
        DeliveryProgress::FuelExhausted { .. }
    ));
    short.discard().unwrap();
    assert_eq!(store.snapshot().unwrap().unwrap(), head);

    for boundary in 1..=9 {
        let mut failing = Observed::new(store.begin(Some("seeded")).unwrap(), Some(boundary));
        let error = run_delivery(&mut failing, 1, RUN, fuel.consumed).unwrap_err();
        assert_eq!(error.kind, StoreErrorKind::Storage);
        assert_eq!(failing.changes.len(), boundary);
        assert_eq!(store.snapshot().unwrap().unwrap(), head);
    }

    let mut exact = Observed::new(store.begin(Some("seeded")).unwrap(), None);
    let DeliveryProgress::Quiescent { fuel: exact_fuel } =
        run_delivery(&mut exact, 1, RUN, fuel.consumed).unwrap()
    else {
        panic!("exact cutoff did not finish");
    };
    assert_eq!(exact_fuel.remaining, 0);
    let field_changes: Vec<_> = exact
        .changes
        .iter()
        .filter_map(|change| match change {
            Change::Put(key, _) if key.key.starts_with(FIELD) => Some((key.clone(), true)),
            Change::Delete(key) if key.key.starts_with(FIELD) => Some((key.clone(), false)),
            _ => None,
        })
        .collect();
    for (index, (key, _)) in field_changes.iter().enumerate() {
        let retained = index == 2;
        assert_eq!(
            exact.group.read_bounded(key, 131_073).unwrap().is_some(),
            retained
        );
    }
    publish(exact, "committed");
    let committed = store.snapshot().unwrap().unwrap();
    assert_eq!(
        store.batch(&committed, "committed").unwrap().unwrap()[0].payload,
        [6, 8, 4, 9, 1]
    );
}

#[test]
fn selected_origin_rejects_another_evaluation_of_the_same_opener() {
    const SETUP: &str = "
        function build() { return class { arrow = () => super.value; }; }
        const A = build(), B = build();
        const first = new A(), second = new B();
    ";
    const PROBE: &str = "second.arrow();";
    let store = setup(&[SETUP, PROBE]);
    let mut seeded = Observed::new(store.begin(Some("installed")).unwrap(), None);
    assert!(matches!(
        run_delivery(&mut seeded, 1, SETUP, BUDGET).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    let [(first, older), (second, newer)] = seeded
        .changes
        .iter()
        .filter_map(|change| match change {
            Change::Put(key, value) if key.key.starts_with(ORIGIN) => {
                Some((key.clone(), value.clone()))
            }
            _ => None,
        })
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    assert_ne!(first, second);
    assert_ne!(older, newer);
    seeded.stage_group(&[Change::Put(second, older)]).unwrap();
    publish(seeded, "rebound");

    let mut corrupted = store.begin(Some("rebound")).unwrap();
    let error = run_delivery(&mut corrupted, 1, PROBE, BUDGET).unwrap_err();
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
    assert!(error.diagnostic.contains("capture prefix"), "{error}");
}

#[test]
fn selected_new_target_only_arrow_rejects_defined_capture() {
    const SETUP: &str = "
        const classArrow = new (class { target = () => new.target; })().target;
        function F() { this.target = () => new.target; }
        const ordinary = new F().target;
    ";
    const PROBE: &str = "classArrow();";
    let store = setup(&[SETUP, PROBE]);
    let mut seeded = Observed::new(store.begin(Some("installed")).unwrap(), None);
    assert!(matches!(
        run_delivery(&mut seeded, 1, SETUP, BUDGET).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    let [(synthetic, absent), (_, present)] = seeded
        .changes
        .iter()
        .filter_map(|change| match change {
            Change::Put(key, value) if key.key.starts_with(TARGET) => {
                Some((key.clone(), value.clone()))
            }
            _ => None,
        })
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    assert_eq!(absent, [0]);
    assert_ne!(present, absent);
    seeded
        .stage_group(&[Change::Put(synthetic, present)])
        .unwrap();
    publish(seeded, "rebound");

    let mut corrupted = store.begin(Some("rebound")).unwrap();
    let error = run_delivery(&mut corrupted, 1, PROBE, BUDGET).unwrap_err();
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
    assert!(
        error.diagnostic.contains("defined new.target capture"),
        "{error}"
    );
}

#[test]
fn selected_field_debits_exact_canonical_key_width() {
    const DEFINE: &str = "class X { [key]; }";
    const CONSTRUCT: &str = "new X();";

    let mut previous = None;
    for units in [1, 97] {
        let key = format!("const key = '{}';", "κ".repeat(units));
        let store = setup(&[&key, DEFINE, CONSTRUCT]);
        let mut group = Observed::new(store.begin(Some("installed")).unwrap(), None);
        for source in [&key, DEFINE] {
            assert!(matches!(
                run_delivery(&mut group, 1, source, BUDGET).unwrap(),
                DeliveryProgress::Quiescent { .. }
            ));
        }
        let [Change::Put(_, payload)] = group.changes.as_slice() else {
            panic!("discovery did not stage exactly one computed key");
        };
        assert_eq!(payload.len(), 1 + units * 2);

        let DeliveryProgress::Quiescent { fuel } =
            run_delivery(&mut group, 1, CONSTRUCT, BUDGET).unwrap()
        else {
            panic!("construction did not complete");
        };
        assert_eq!(group.field_reads, 1);
        if let Some(short) = previous {
            assert_eq!(fuel.consumed - short, (units as u64 - 1) * 2);
        }
        previous = Some(fuel.consumed);
    }
}
