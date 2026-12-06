//! Compiler-free process driver for the rooted native delivery restart trial.
#![forbid(unsafe_code)]

use std::ffi::OsString;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;

use ironhorse_snapshot::machine::{
    begin_publication_store_session, checkpoint_publication_to_store, resume_publication_at,
    StoreSession,
};
use ironhorse_snapshot::publication::{Effect, PublicationProfile, PublicationRequest};
use ironhorse_snapshot::store::HeapStore;
use ironhorse_snapshot::Signature;
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::aot::{
    AuthorizedRootedScript, SourceBinding, VerifiedRootedScript, MAX_ARTIFACT_BYTES,
    MAX_SOURCE_UNITS, MAX_VERIFIER_SCRATCH, MAX_VERIFIER_WORK, TRUSTED_SCRIPT_CONTEXT,
};
use ironhorse_vm::sha256::{hex, Sha256};
use ironhorse_vm::{
    parse_symbols_checked, DeliveryCompletion, DeliveryError, DeliveryLimits, DeliveryOutcome,
    Interp,
};

#[path = "ih_aot_rooted_restart/binding.rs"]
mod binding;
use binding::{capture_rooted_bindings, validate_rooted_bindings};

const BOOT_CODE: &str = "4ed825b1699143b50acd6f9edcb21793b5963eb947fb7d7a635939f0776d0e59";
const BOOT_SYMBOLS: &str = "583f9257547aff6020d746ff0c69af5c0d952d4c89425be70b306b28730e875d";
const SLOTS: u32 = 1_000_000;
const CHUNKS: usize = 256 * 1024 * 1024;
const TAG: u32 = 7;
const RAW: u64 = 18_994_072;
const WHOLE: u64 = 289;
const DISPATCHES: u64 = 272;
const FUNDED: u64 = 1_000_000;
const RECORDS: usize = 4;
const OUTPUT_BYTES: usize = 32;
const EXPECTED_EFFECTS: [(u32, &[u8]); 2] =
    [(TAG, &[1, 1, 1, 1]), (TAG, &[47, 47, 8, 48, 47, 8, 51, 51])];

fn require(condition: bool, message: &str) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(message.to_owned())
    }
}

fn read_atom(path: &Path) -> Result<Vec<u8>, String> {
    let file = File::open(path).map_err(|err| format!("open {}: {err}", path.display()))?;
    let metadata = file.metadata().map_err(|err| err.to_string())?;
    require(
        metadata.is_file() && metadata.len() <= MAX_ARTIFACT_BYTES as u64,
        "expected a bounded regular file",
    )?;
    let mut bytes = Vec::new();
    file.take((MAX_ARTIFACT_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|err| err.to_string())?;
    require(bytes.len() <= MAX_ARTIFACT_BYTES, "atom size limit")?;
    Ok(bytes)
}

fn digest(bytes: &[u8]) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(bytes);
    hash.finalize()
}

fn boot(code: &[u8], symbols: &[u8]) -> Result<Interp, String> {
    let names = parse_symbols_checked(symbols).map_err(|err| format!("boot symbols: {err:?}"))?;
    let mut machine = Interp::new();
    ceilings(&mut machine)?;
    machine.link_intrinsics(&names);
    machine
        .install_native_delivery_emit(TAG)
        .map_err(|err| format!("install emit: {err:?}"))?;
    let outcome = machine.run(code);
    require(outcome.completed && machine.is_quiescent(), "locked boot")?;
    println!(
        "boot raw={} dispatches={}",
        outcome.meter_raw_this_run, outcome.dispatched_this_run
    );
    Ok(machine)
}

fn ceilings(machine: &mut Interp) -> Result<(), String> {
    machine
        .set_slot_ceiling(SLOTS)
        .map_err(|err| format!("slot ceiling: {err:?}"))?;
    machine
        .set_chunk_ceiling(CHUNKS)
        .map_err(|err| format!("chunk ceiling: {err:?}"))
}

fn authorize<'artifact, 'wire>(
    artifact: &'artifact VerifiedRootedScript<'wire>,
    pinned_id: &OsString,
    source: &OsString,
) -> Result<AuthorizedRootedScript<'artifact, 'wire>, String> {
    let artifact_id = *artifact.artifact_id();
    require(
        pinned_id
            .to_str()
            .is_some_and(|value| value == hex(&artifact_id)),
        "artifact differs from trusted catalog",
    )?;
    let invalid_source = "invalid UTF-16LE hex source from the trusted catalog";
    let source = source.to_str().ok_or(invalid_source)?.as_bytes();
    require(
        source.len() <= MAX_SOURCE_UNITS * 4 && source.len().is_multiple_of(4),
        invalid_source,
    )?;
    let digit = |byte| {
        char::from(byte)
            .to_digit(16)
            .map(|value| value as u8)
            .ok_or(invalid_source)
    };
    let source = source
        .chunks_exact(4)
        .map(|unit| {
            let low = (digit(unit[0])? << 4) | digit(unit[1])?;
            let high = (digit(unit[2])? << 4) | digit(unit[3])?;
            Ok::<_, &str>(u16::from_le_bytes([low, high]))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let binding = SourceBinding {
        artifact_id,
        context: TRUSTED_SCRIPT_CONTEXT,
        entry: 0,
        source: &source,
    };
    artifact
        .authorize_root(&binding, &source)
        .map_err(|err| format!("catalog rejected: {err:?}"))
}

fn limits(fuel: u64) -> DeliveryLimits {
    DeliveryLimits {
        fuel,
        max_output_records: RECORDS,
        max_output_bytes: OUTPUT_BYTES,
    }
}

fn profile(seed: &[u8; 32], invoke: &[u8; 32]) -> PublicationProfile {
    let mut hash = Sha256::new();
    hash.update(b"IH-AOT-ROOTED-SQLITE-1/native-delivery-baseline");
    hash.update(BOOT_CODE.as_bytes());
    hash.update(BOOT_SYMBOLS.as_bytes());
    hash.update(&Interp::boot_fingerprint());
    hash.update(&ironhorse_vm::cost_table::digest());
    hash.update(ironhorse_vm::MATH_PROVIDER.as_bytes());
    hash.update(seed);
    hash.update(invoke);
    hash.update(&TAG.to_be_bytes());
    hash.update(&SLOTS.to_be_bytes());
    hash.update(&(CHUNKS as u64).to_be_bytes());
    hash.update(&(RECORDS as u64).to_be_bytes());
    hash.update(&(OUTPUT_BYTES as u64).to_be_bytes());
    hash.finalize()
}

struct History {
    store: SqliteHeapStore,
    profile: PublicationProfile,
    signature: Signature,
}

impl History {
    fn publish(
        &mut self,
        session: &mut StoreSession,
        ordinal: u8,
        outcome: DeliveryOutcome,
        transaction: Vec<u8>,
    ) -> Result<(), String> {
        let current = self
            .store
            .read_publication_metadata(self.profile)
            .map_err(|err| format!("read predecessor: {err:?}"))?;
        require(
            current.frontier + 1 == u64::from(ordinal),
            "publication frontier",
        )?;
        require(
            outcome.completion == DeliveryCompletion::Return,
            "native delivery did not return normally",
        )?;
        let effects: Vec<_> = outcome
            .outputs
            .into_iter()
            .map(|output| Effect {
                tag: output.tag,
                bytes: output.bytes,
            })
            .collect();
        let mut input = Sha256::new();
        input.update(&self.profile);
        input.update(&[ordinal]);
        input.update(&outcome.receipt.raw.to_be_bytes());
        input.update(&outcome.receipt.whole.to_be_bytes());
        input.update(&outcome.receipt.remaining.to_be_bytes());
        let request = PublicationRequest {
            expected: current.head,
            profile: self.profile,
            id: [ordinal; 16],
            input_count: 1,
            input_digest: input.finalize(),
            effects: effects.clone(),
            transaction,
        };
        session.set_cranks(u64::from(ordinal));
        checkpoint_publication_to_store(session, &self.signature, &mut self.store, &request)
            .map_err(|err| format!("publish: {err:?}"))?;
        let committed = self
            .store
            .read_publication(self.profile)
            .map_err(|err| format!("read committed successor: {err:?}"))?;
        let output_matches = if effects.is_empty() {
            committed.pending.is_empty()
        } else {
            committed
                .pending
                .last()
                .is_some_and(|batch| batch.proof.id == request.id && batch.effects == effects)
        };
        require(
            committed.frontier == u64::from(ordinal)
                && committed.head != current.head
                && committed.transaction == request.transaction
                && output_matches,
            "published successor differs from staged delivery",
        )?;
        println!("published frontier={ordinal}");
        Ok(())
    }

    fn resume(
        &self,
        seed: &AuthorizedRootedScript<'_, '_>,
        frontier: u64,
    ) -> Result<StoreSession, String> {
        let metadata = self
            .store
            .read_publication_metadata(self.profile)
            .map_err(|err| format!("read predecessor: {err:?}"))?;
        require(
            metadata.frontier == frontier,
            "unexpected publication frontier",
        )?;
        let started = Instant::now();
        let mut provisional = resume_publication_at(&self.store, &self.signature, &metadata)
            .map_err(|err| format!("restore provisional session: {err:?}"))?;
        let restore_us = started.elapsed().as_micros();
        require(
            provisional.machine().native_delivery_emit_tag() == Some(TAG),
            "restored emit tag differs from trusted catalog",
        )?;
        let started = Instant::now();
        validate_rooted_bindings(provisional.machine(), seed, &metadata.transaction)
            .map_err(|err| format!("restore rooted binding: {err:?}"))?;
        let binding_us = started.elapsed().as_micros();
        ceilings(provisional.machine_mut())?;
        println!(
            "validated frontier={} restore_us={restore_us} binding_us={binding_us} binding_bytes={} positional_names={}",
            metadata.frontier,
            metadata.transaction.len(),
            provisional.machine().program_symbol_names().len()
        );
        Ok(provisional)
    }
}

fn invoke(
    history: &mut History,
    session: &mut StoreSession,
    seed: &AuthorizedRootedScript<'_, '_>,
    invoke: &AuthorizedRootedScript<'_, '_>,
) -> Result<(), String> {
    let outcome = invoke
        .run_delivery(session.machine_mut(), limits(WHOLE))
        .map_err(|err| format!("invocation execution: {err:?}"))?;
    let effects: Vec<_> = outcome
        .outputs
        .iter()
        .map(|output| (output.tag, output.bytes.as_slice()))
        .collect();
    require(effects == EXPECTED_EFFECTS, "unexpected ordered effects")?;
    require(
        (
            outcome.receipt.raw,
            outcome.receipt.whole,
            outcome.receipt.remaining,
            outcome.dispatched,
        ) == (RAW, WHOLE, 0, DISPATCHES),
        "unexpected invocation receipt",
    )?;
    println!(
        "invoke raw={} whole={} remaining={} dispatches={} effects={effects:?}",
        outcome.receipt.raw, outcome.receipt.whole, outcome.receipt.remaining, outcome.dispatched
    );
    let binding = capture_rooted_bindings(session.machine(), seed)
        .map_err(|err| format!("capture invocation binding: {err:?}"))?;
    history.publish(session, 2, outcome, binding)
}

fn run(args: &[OsString]) -> Result<(), String> {
    const USAGE: &str = "usage: ih_aot_rooted_restart uninterrupted|publish|resume|inspect DB BOOT_CODE BOOT_SYMBOLS SEED_AOT INVOKE_AOT SEED_SHA256 INVOKE_SHA256 SEED_UTF16LE_HEX INVOKE_UTF16LE_HEX";
    let [mode, path, boot_code, boot_symbols, seed_path, invoke_path, seed_id, invoke_id, seed_source, invoke_source] =
        args
    else {
        return Err(USAGE.to_owned());
    };
    let mode = mode.to_str().ok_or(USAGE)?;
    require(
        matches!(mode, "uninterrupted" | "publish" | "resume" | "inspect"),
        USAGE,
    )?;
    require(
        ironhorse_vm::MATH_PROVIDER == "libm-0.2.16-soft",
        "software math provider differs from the native delivery trial",
    )?;
    println!("math_provider={}", ironhorse_vm::MATH_PROVIDER);

    let boot_code = read_atom(Path::new(boot_code))?;
    let boot_symbols = read_atom(Path::new(boot_symbols))?;
    require(
        hex(&digest(&boot_code)) == BOOT_CODE && hex(&digest(&boot_symbols)) == BOOT_SYMBOLS,
        "boot differs from pinned ordinary compiler atoms",
    )?;
    let seed_wire = read_atom(Path::new(seed_path))?;
    let invoke_wire = read_atom(Path::new(invoke_path))?;
    let (seed_artifact, seed_usage) = VerifiedRootedScript::verify_with_limits(
        &seed_wire,
        MAX_VERIFIER_WORK,
        MAX_VERIFIER_SCRATCH,
    )
    .map_err(|err| format!("seed verifier rejected: {err:?}"))?;
    let (invoke_artifact, invoke_usage) = VerifiedRootedScript::verify_with_limits(
        &invoke_wire,
        MAX_VERIFIER_WORK - seed_usage.work,
        MAX_VERIFIER_SCRATCH,
    )
    .map_err(|err| format!("invocation verifier rejected: {err:?}"))?;
    println!("verified seed={seed_usage:?} invocation={invoke_usage:?}");
    let seed = authorize(&seed_artifact, seed_id, seed_source)?;
    let invocation = authorize(&invoke_artifact, invoke_id, invoke_source)?;
    let profile = profile(seed_artifact.artifact_id(), invoke_artifact.artifact_id());
    let path = Path::new(path);
    if matches!(mode, "resume" | "inspect") {
        require(path.is_file(), "expected an existing publication database")?;
    }
    let mut history = History {
        store: SqliteHeapStore::open_publication(path, profile)
            .map_err(|err| format!("open publication store: {err:?}"))?,
        profile,
        signature: Signature::new(format!("IH-AOT-ROOTED-SQLITE-1/{}", hex(&profile))),
    };
    if matches!(mode, "uninterrupted" | "publish") {
        let machine = boot(&boot_code, &boot_symbols)?;
        let mut session = begin_publication_store_session(
            machine,
            &history.signature,
            &mut history.store,
            profile,
            b"",
        )
        .map_err(|(_, err)| format!("bootstrap publication store: {err:?}"))?;
        let outcome = seed
            .run_delivery(session.machine_mut(), limits(FUNDED))
            .map_err(|err| format!("seed execution: {err:?}"))?;
        require(outcome.outputs.is_empty(), "seed emitted effects")?;
        println!(
            "seed raw={} whole={} dispatches={}",
            outcome.receipt.raw, outcome.receipt.whole, outcome.dispatched
        );
        let binding = capture_rooted_bindings(session.machine(), &seed)
            .map_err(|err| format!("capture seed binding: {err:?}"))?;
        history.publish(&mut session, 1, outcome, binding)?;
        return if mode == "uninterrupted" {
            invoke(&mut history, &mut session, &seed, &invocation)
        } else {
            Ok(())
        };
    }

    let predecessor = history
        .store
        .read_publication(profile)
        .map_err(|err| format!("read committed predecessor: {err:?}"))?;
    if mode == "inspect" {
        let _session = history.resume(&seed, 2)?;
        let effects: Vec<_> = predecessor
            .pending
            .iter()
            .flat_map(|batch| &batch.effects)
            .map(|effect| (effect.tag, effect.bytes.as_slice()))
            .collect();
        require(
            effects == EXPECTED_EFFECTS,
            "unexpected committed effects on fresh inspection",
        )?;
        println!("inspected frontier=2 effects={effects:?}");
        return Ok(());
    }
    let mut provisional = history.resume(&seed, 1)?;
    let refusal = invocation.run_delivery(provisional.machine_mut(), limits(WHOLE - 1));
    require(
        matches!(
            refusal,
            Err(DeliveryError::Fuel {
                attempted_raw: Some(RAW),
                attempted_whole: Some(WHOLE),
                last_settled_raw: 18_863_000,
            })
        ),
        &format!("short delivery outcome: {refusal:?}"),
    )?;
    println!("short delivery refused: {refusal:?}");
    drop(provisional);
    let retained = history
        .store
        .read_publication(profile)
        .map_err(|err| format!("read retained predecessor: {err:?}"))?;
    require(
        retained == predecessor,
        "short delivery changed the predecessor",
    )?;
    let mut session = history.resume(&seed, 1)?;
    invoke(&mut history, &mut session, &seed, &invocation)
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    println!("pid={}", std::process::id());
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("ih_aot_rooted_restart: {err}");
            ExitCode::FAILURE
        }
    }
}
