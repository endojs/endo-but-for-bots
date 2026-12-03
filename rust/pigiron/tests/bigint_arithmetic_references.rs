//! Code and suspended-reference witnesses for BIGINT-OPS-REFERENCE-1 and RESTART-1.
#![cfg(all(
    feature = "conformance-cli",
    feature = "browser-cli",
    feature = "native-sqlite",
    not(target_arch = "wasm32")
))]

use std::{env, ops::Range, process::Command};

use pigiron::{
    heap::Value,
    program_wire::{
        compile_artifact_for_profile, install_for_profile, load_artifact, resolve_for_profile,
        CompiledArtifact, ScriptProfile,
    },
    sqlite::SqliteStore,
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup},
    vm::{
        admit_guest_compartment, create_bigint_arithmetic_compartment,
        create_bigint_primitive_compartment, evaluate, DeliveryProgress, Evaluation, GuestError,
    },
};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;
use cold::Fixture;

const PRIOR: ScriptProfile = ScriptProfile::BigIntPrimitive46;
const PROFILE: ScriptProfile = ScriptProfile::BigIntArithmetic47;
const FUEL: u64 = 1_000_000;

fn compile(source: &str, profile: ScriptProfile) -> CompiledArtifact {
    compile_artifact_for_profile(source, profile)
        .unwrap_or_else(|error| panic!("compile under {profile:?}: {error:?}\n{source}"))
}

fn field(bytes: &[u8], start: usize) -> usize {
    u32::from_le_bytes(bytes[start..start + 4].try_into().unwrap()) as usize
}

fn section(bytes: &[u8], index: usize) -> &[u8] {
    let mut start = 56;
    for _ in 0..index {
        start += 4 + field(bytes, start);
    }
    &bytes[start + 4..start + 4 + field(bytes, start)]
}

fn constant_records(bytes: &[u8]) -> Vec<&[u8]> {
    let table = section(bytes, 0);
    let mut next = 4;
    let records = (0..field(table, 0))
        .map(|_| {
            let start = next;
            next += match table[start] {
                1 => 9,
                2 => 5 + 2 * field(table, start + 1),
                3 => 5 + field(table, start + 1),
                tag => panic!("unexpected fixture constant tag {tag:02x}"),
            };
            &table[start..next]
        })
        .collect();
    assert_eq!(next, table.len());
    records
}

fn simple_function_ranges(bytes: &[u8]) -> Vec<Range<usize>> {
    let table = section(bytes, 1);
    let mut next = 4;
    let ranges = (0..field(table, 0))
        .map(|_| {
            let offset = field(table, next);
            let length = field(table, next + 4);
            let arity = u16::from_le_bytes(table[next + 8..next + 10].try_into().unwrap());
            // These rows have simple parameters, no alternate formal layout,
            // and no protected regions or abrupt destinations.
            assert_eq!(&table[next + 18..next + 20], &[0; 2]);
            next += 20 + 4 * usize::from(arity);
            assert_eq!(&table[next..next + 8], &[0; 8]);
            next += 8;
            offset..offset + length
        })
        .collect();
    assert_eq!(next, table.len());
    ranges
}

fn immediate(op: u8, operand: usize) -> [u8; 5] {
    let [a, b, c, d] = u32::try_from(operand).unwrap().to_le_bytes();
    [op, a, b, c, d]
}

#[test]
fn compound_code_uses_canonical_name_indices_and_function_relative_get_offsets() {
    let source = "function f(x, y) { return x += (y *= 1n); }
                  function g(x) { x -= 1n; x /= 1n; return x %= 1n; }";
    let artifact = compile(source, PROFILE);
    let bytes = artifact.bytes();
    assert_eq!(&bytes[..20], b"PIGIRON\0\x02\0\x2f\0\x01\0\0\0\0\0\0\0");
    assert_eq!(load_artifact(bytes).unwrap().profile(), PROFILE);
    assert_eq!(compile(source, PROFILE).bytes(), bytes);
    assert_ne!(compile(source, PRIOR).identity(), artifact.identity());

    assert_eq!(
        constant_records(bytes),
        [
            &[2, 1, 0, 0, 0, b'f', 0][..],
            &[2, 1, 0, 0, 0, b'g', 0],
            &[2, 1, 0, 0, 0, b'x', 0],
            &[2, 1, 0, 0, 0, b'y', 0],
            &[3, 2, 0, 0, 0, 0, 1],
        ],
    );
    let code = section(bytes, 3);
    let ranges = simple_function_ranges(bytes);
    assert_eq!(ranges.len(), 3);
    assert!(ranges[1].start > 0 && ranges[2].start > ranges[1].start);

    let f = &code[ranges[1].clone()];
    let g = &code[ranges[2].clone()];
    let x = immediate(0x8d, 2);
    let y = immediate(0x8d, 3);
    let one = immediate(0x01, 4);
    let f_start = f.windows(x.len()).position(|window| window == x).unwrap();
    let nested = [
        &x[..],
        &y,
        &one,
        &[0x25, 2],
        &immediate(0x8e, f_start + x.len()),
        &[0x25, 0],
        &immediate(0x8e, f_start),
        &[0x31],
    ]
    .concat();
    assert_eq!(&f[f_start..f_start + nested.len()], nested);
    let g_starts: Vec<_> = g
        .windows(x.len())
        .enumerate()
        .filter_map(|(offset, window)| (window == x).then_some(offset))
        .collect();
    assert_eq!(g_starts.len(), 3);
    for (start, operator) in g_starts.into_iter().zip([1, 3, 4]) {
        let expression = [&x[..], &one, &[0x25, operator], &immediate(0x8e, start)].concat();
        assert_eq!(&g[start..start + expression.len()], expression);
    }
}

fn create(group: &mut impl StoreGroup, profile: ScriptProfile) {
    if profile == PROFILE {
        create_bigint_arithmetic_compartment(group, 1, &[]).unwrap();
    } else {
        assert_eq!(profile, PRIOR);
        create_bigint_primitive_compartment(group, 1, &[]).unwrap();
    }
}

fn install(group: &mut impl StoreGroup, profile: ScriptProfile, sources: &[&str]) {
    for source in sources {
        install_for_profile(group, 1, &compile(source, profile), profile).unwrap();
    }
}

fn check(group: &mut impl StoreGroup, profile: ScriptProfile, source: &str) {
    let (progress, result) = evaluate(group, 1, source, FUEL).unwrap();
    assert!(
        matches!(progress, DeliveryProgress::Quiescent { fuel } if fuel.schedule == profile.schedule()),
        "{profile:?}: {progress:?}: {source}"
    );
    assert!(
        matches!(result, Some(Evaluation::Completed(Value::Bool(true)))),
        "{profile:?}: {result:?}: {source}"
    );
}

fn publish(group: impl StoreGroup) {
    let format_version = group.checkpoint_format().to_owned();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "parked".into(),
                format_version,
                consumer: vec![],
            },
            &[],
        ),
        Publication::Committed(_)
    ));
}

const GRANT_SETUP: &str = "globalThis.child = new Compartment(); true;";
const NUMBER_GRANT: &str = "(function (x) { return x += 2; })(40);";
const BIGINT_GRANT: &str = "(function (x) { return x += 2n; })(40n);";
const NUMBER_CALL: &str = "child.evaluate('(function (x) { return x += 2; })(40);') === 42;";
const BIGINT_CALL: &str = "child.evaluate('(function (x) { return x += 2n; })(40n);') === 42n;";

#[test]
#[ignore = "invoked in a fresh process with the persisted grants"]
fn profile_grants_child() {
    let sqlite = SqliteStore::open(env::var_os("PIGIRON_ARITHMETIC_GRANTS_DB").unwrap()).unwrap();
    let profile = match env::var("PIGIRON_ARITHMETIC_GRANTS_PROFILE")
        .unwrap()
        .as_str()
    {
        "46" => PRIOR,
        "47" => PROFILE,
        value => panic!("unexpected profile {value}"),
    };
    let other = if profile == PROFILE { PRIOR } else { PROFILE };
    let mut group = sqlite.begin(Some("parked")).unwrap();
    for source in [NUMBER_CALL, BIGINT_CALL] {
        assert!(resolve_for_profile(&mut group, 1, source, profile).is_ok());
        assert!(resolve_for_profile(&mut group, 1, source, other).is_err());
    }
    check(&mut group, profile, NUMBER_CALL);
    if profile == PROFILE {
        check(&mut group, profile, BIGINT_CALL);
    } else {
        assert!(matches!(
            evaluate(&mut group, 1, BIGINT_CALL, FUEL).unwrap(),
            (
                DeliveryProgress::Rejected,
                Some(Evaluation::Abrupt(GuestError::Unsupported))
            )
        ));
        check(&mut group, profile, NUMBER_CALL);
    }
}

#[test]
fn grants_authenticate_code_per_profile_in_a_fresh_process() {
    for (profile, other, format) in [(PRIOR, PROFILE, "46"), (PROFILE, PRIOR, "47")] {
        let fixture = Fixture::new();
        let path = fixture.path();
        let sqlite = SqliteStore::open(&path).unwrap();
        let mut group = sqlite.begin(None).unwrap();
        create(&mut group, profile);
        assert_eq!(group.checkpoint_format(), format);
        install(
            &mut group,
            profile,
            &[GRANT_SETUP, NUMBER_CALL, BIGINT_CALL],
        );
        check(&mut group, profile, GRANT_SETUP);
        for source in [NUMBER_GRANT, BIGINT_GRANT] {
            let foreign = compile(source, other);
            assert!(admit_guest_compartment(&mut group, 1, "child", &foreign).is_err());
            let artifact = compile(source, profile);
            assert_ne!(artifact.identity(), foreign.identity());
            admit_guest_compartment(&mut group, 1, "child", &artifact).unwrap();
        }
        publish(group);
        drop(sqlite);
        let result = Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "profile_grants_child",
                "--ignored",
                "--nocapture",
            ])
            .env("PIGIRON_ARITHMETIC_GRANTS_DB", &path)
            .env("PIGIRON_ARITHMETIC_GRANTS_PROFILE", format)
            .output()
            .unwrap();
        assert!(
            result.status.success() && String::from_utf8_lossy(&result.stdout).contains("1 passed"),
            "profile {profile:?}: {}\n{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
    }
}

const PARK: &str = r#"
    let resolve;
    const pending = new Promise(yes => { resolve = yes; });
    const events = [];
    let asyncResult, asyncGeneratorResult;
    function operand(label) {
        return { valueOf() { events.push(label + 'coerce'); return 3n; } };
    }
    function target(label) {
        const original = {
            get item() {
                events.push(label + 'get');
                return { valueOf() { events.push(label + 'old'); return 4n; } };
            },
            set item(value) { events.push(label + 'set' + value); },
        };
        return {
            original,
            key: {
                [Symbol.toPrimitive](hint) { events.push(label + hint); return 'item'; }
            }
        };
    }
    const a = target('a');
    const g = target('g');
    const h = target('h');
    async function run() {
        let outer = 2n, inner = 5n;
        const value = outer += (inner *= (a.original[a.key] *=
            (events.push('apause'), await pending)));
        asyncResult = [value, outer, inner];
    }
    function* step() {
        return g.original[g.key] *= (events.push('gpause'), yield 'parked');
    }
    async function* stepAsync() {
        return h.original[h.key] *= (events.push('hpause'), await pending);
    }
    run();
    const generator = step();
    const parked = generator.next().value === 'parked';
    stepAsync().next().then(result => { asyncGeneratorResult = result; });
    parked && events.join(',') === 'astring,aget,apause,gstring,gget,gpause,hstring,hget,hpause';
"#;
const RESUME: &str = r#"
    const replacement = {
        get item() { throw 'replacement getter'; },
        set item(value) { throw value; }
    };
    a.original = g.original = h.original = replacement;
    a.key = g.key = h.key = 'unexpected key';
    const result = generator.next(operand('g'));
    resolve(operand('p'));
    result.done && result.value === 12n;
"#;
// The profile saves one canonical property key for both the read and write.
const VERIFY: &str = r#"
    asyncResult[0] === 62n && asyncResult[1] === 62n && asyncResult[2] === 60n &&
        asyncGeneratorResult.done && asyncGeneratorResult.value === 12n &&
        events.join(',') === 'astring,aget,apause,gstring,gget,gpause,hstring,hget,hpause,' +
            'gold,gcoerce,gset12,aold,pcoerce,aset12,hold,pcoerce,hset12';
"#;

#[test]
fn nested_references_and_computed_member_order_survive_reopen() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create(&mut group, PROFILE);
    install(&mut group, PROFILE, &[PARK, RESUME, VERIFY]);
    check(&mut group, PROFILE, PARK);
    publish(group);

    let lineage = "bigint-arithmetic-references";
    let image = store.export_checkpoint(lineage).unwrap().to_json();
    let slots: Vec<Vec<u8>> = image["points"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|row| {
            let key: Vec<u8> = serde_json::from_value(row[0][1].clone()).unwrap();
            key.windows(b"binding-reference/".len())
                .any(|window| window == b"binding-reference/")
                .then(|| serde_json::from_value(row[1].clone()).unwrap())
        })
        .collect();
    assert_eq!(slots.len(), 2);
    for slot in &slots {
        assert_eq!(slot.len(), 13);
        assert_eq!(slot[4], 0);
    }
    assert!(slots[0][..4] < slots[1][..4]);
    assert_eq!(slots[0][5..], slots[1][5..]);

    let checkpoint =
        pigiron::store::transfer::LogicalCheckpoint::from_json(&image, lineage).unwrap();
    let restored = MemoryStore::from_checkpoint(checkpoint);
    let mut group = restored.begin(Some("parked")).unwrap();
    check(&mut group, PROFILE, RESUME);
    check(&mut group, PROFILE, VERIFY);
}
