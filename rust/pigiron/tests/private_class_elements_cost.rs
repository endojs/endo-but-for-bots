//! Bounded point work, canonical field byte debits, and rollback cutoffs.

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{
        Change, MemoryStore, NextHead, Output, PointKey, Publication, Store, StoreError,
        StoreErrorKind, StoreGroup, PRIVATE_CLASS_ELEMENTS_FORMAT,
    },
    vm::{create_private_class_elements_compartment, run_delivery, DeliveryProgress},
};

const PROFILE: ScriptProfile = ScriptProfile::PrivateClassElements;
const BUDGET: u64 = 1_000_000;
const ELEMENT: &[u8] = b"script-private-element/";
const METHOD: &[u8] = b"script-private-class-method/";
const SCOPE: &[u8] = b"script-private-class-scope/";

struct Observed<G> {
    group: G,
    element_reads: usize,
    method_reads: usize,
    private_mutations: usize,
    fail_at_mutation: Option<usize>,
}

impl<G: StoreGroup> Observed<G> {
    fn new(group: G) -> Self {
        Self {
            group,
            element_reads: 0,
            method_reads: 0,
            private_mutations: 0,
            fail_at_mutation: None,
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
        assert!(keys.iter().all(|key| {
            ![ELEMENT, METHOD, SCOPE]
                .iter()
                .any(|prefix| key.key.starts_with(prefix))
        }));
        self.group.read(keys)
    }

    fn read_bounded(
        &mut self,
        key: &PointKey,
        width: usize,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        if key.key.starts_with(ELEMENT) {
            assert_eq!(width, 131_074);
            self.element_reads += 1;
        } else if key.key.starts_with(METHOD) {
            assert_eq!(width, 8);
            self.method_reads += 1;
        } else if key.key.starts_with(SCOPE) {
            assert_eq!(width, 12);
        }
        self.group.read_bounded(key, width)
    }

    fn stage(&mut self, changes: &[Change], outputs: &[Output]) -> Result<(), StoreError> {
        for change in changes {
            let key = match change {
                Change::Put(key, _) | Change::Delete(key) => key,
            };
            if [ELEMENT, METHOD, SCOPE]
                .iter()
                .any(|prefix| key.key.starts_with(prefix))
            {
                self.private_mutations += 1;
                if self.fail_at_mutation == Some(self.private_mutations) {
                    return Err(StoreError {
                        kind: StoreErrorKind::Storage,
                        diagnostic: "injected private element mutation".into(),
                    });
                }
            }
        }
        self.group.stage(changes, outputs)
    }
}

fn publish(group: impl StoreGroup, revision: &str) {
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: PRIVATE_CLASS_ELEMENTS_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[]
        ),
        Publication::Committed(_)
    ));
}

fn setup(seed: &str, probes: &[&str]) -> MemoryStore {
    setup_with_endowments(seed, probes, &[])
}

fn setup_with_endowments(
    seed: &str,
    probes: &[&str],
    endowments: &[pigiron::vm::Endowment],
) -> MemoryStore {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_private_class_elements_compartment(&mut group, 1, endowments).unwrap();
    for &source in std::iter::once(&seed).chain(probes) {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    assert!(matches!(
        run_delivery(&mut group, 1, seed, BUDGET).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    publish(group, "seeded");
    store
}

#[test]
fn field_fetch_and_put_debit_the_exact_encoded_payload_width() {
    const GET: &str = "box.read();";
    const SET: &str = "box.write();";
    let mut previous: Option<[u64; 2]> = None;
    for units in [1, 97] {
        let seed = format!(
            "
            const payload = '{}';
            class C {{
                #field = payload;
                read() {{ return this.#field; }}
                write() {{ this.#field = payload; }}
            }}
            const box = new C();
            ",
            "κ".repeat(units)
        );
        let store = setup(&seed, &[GET, SET]);
        let mut fuel = [0; 2];
        for (index, source) in [GET, SET].into_iter().enumerate() {
            let mut group = Observed::new(store.begin(Some("seeded")).unwrap());
            let DeliveryProgress::Quiescent { fuel: account } =
                run_delivery(&mut group, 1, source, BUDGET).unwrap()
            else {
                panic!("private field operation did not complete");
            };
            assert_eq!(account.schedule, "pigiron-script-work-38");
            assert_eq!(group.element_reads, 1);
            assert_eq!(group.method_reads, 0);
            assert_eq!(group.private_mutations, index);
            fuel[index] = account.consumed;
            group.discard().unwrap();
        }
        if let Some([short_get, short_set]) = previous {
            assert_eq!(fuel[0] - short_get, (units as u64 - 1) * 2);
            assert_eq!(fuel[1] - short_set, (units as u64 - 1) * 4);
        }
        previous = Some(fuel);
    }
}

#[test]
fn brand_check_skips_callable_points_and_update_rechecks_its_element() {
    const SEED: &str = "
        class C {
            #field = 4;
            #method() {}
            hasMethod() { return #method in this; }
            update() { return this.#field++; }
        }
        const box = new C();
    ";
    const BRAND: &str = "box.hasMethod();";
    const UPDATE: &str = "box.update();";
    let store = setup(SEED, &[BRAND, UPDATE]);
    let head = store.snapshot().unwrap().unwrap();
    let mut brand = Observed::new(store.begin(Some("seeded")).unwrap());
    assert!(matches!(
        run_delivery(&mut brand, 1, BRAND, BUDGET).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    assert_eq!(brand.element_reads, 1);
    assert_eq!(brand.method_reads, 0);
    assert_eq!(brand.private_mutations, 0);
    brand.discard().unwrap();

    let mut control = Observed::new(store.begin(Some("seeded")).unwrap());
    let DeliveryProgress::Quiescent { fuel } =
        run_delivery(&mut control, 1, UPDATE, BUDGET).unwrap()
    else {
        panic!("private update did not complete");
    };
    assert_eq!(control.element_reads, 2);
    assert_eq!(control.method_reads, 0);
    assert_eq!(control.private_mutations, 1);
    control.discard().unwrap();

    let mut short = Observed::new(store.begin(Some("seeded")).unwrap());
    assert!(matches!(
        run_delivery(&mut short, 1, UPDATE, fuel.consumed - 1).unwrap(),
        DeliveryProgress::FuelExhausted { .. }
    ));
    short.discard().unwrap();
    assert_eq!(store.snapshot().unwrap().unwrap(), head);

    let mut broken = Observed::new(store.begin(Some("seeded")).unwrap());
    broken.fail_at_mutation = Some(1);
    let stop = run_delivery(&mut broken, 1, UPDATE, fuel.consumed).unwrap_err();
    assert_eq!(stop.kind, StoreErrorKind::Storage);
    assert_eq!(store.snapshot().unwrap().unwrap(), head);

    let mut exact = Observed::new(store.begin(Some("seeded")).unwrap());
    let DeliveryProgress::Quiescent { fuel } =
        run_delivery(&mut exact, 1, UPDATE, fuel.consumed).unwrap()
    else {
        panic!("private update failed with its exact budget");
    };
    assert_eq!(fuel.remaining, 0);
    publish(exact, "updated");
}

#[test]
fn receiver_authority_debits_match_the_points_selected_for_each_kind() {
    const PROBE: &str = "C.has(target);";
    const CONTROL: &str = "C.skip(target);";
    let mut costs = Vec::new();
    for target in ["Map", "{}", "out"] {
        let seed = format!("const target = {target}; class C {{ #x; static has(o) {{ return #x in o; }} static skip(o) {{ return false; }} }}");
        let store = setup_with_endowments(
            &seed,
            &[PROBE, CONTROL],
            &[pigiron::vm::Endowment {
                name: "out".into(),
                tag: 38,
            }],
        );
        let work = |source| {
            let mut group = store.begin(Some("seeded")).unwrap();
            let DeliveryProgress::Quiescent { fuel } =
                run_delivery(&mut group, 1, source, BUDGET).unwrap()
            else {
                panic!("expected successful probe")
            };
            group.discard().unwrap();
            fuel.consumed
        };
        costs.push(work(PROBE) - work(CONTROL));
    }
    // An allocated receiver checks frontier and object. A ByteOut checks frontier,
    // function identity, authority home, compartment global and its ordinary kind.
    assert_eq!(costs, [costs[0], costs[0] + 2, costs[0] + 5]);
}
