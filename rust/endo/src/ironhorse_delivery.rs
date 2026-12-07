//! Opt-in, single-owner native delivery for trusted strict Script fixtures.
//! The owner retains its inputs until the corresponding frontier is durable.
//! No caller-supplied host functions, bytecode or live guest handles cross this API.
#![forbid(unsafe_code)]

use ironhorse_compile::{compile_atoms_goal, Goal};
use ironhorse_snapshot::machine::{
    begin_publication_store_session, checkpoint_publication_to_store, resume_publication_at,
    resume_publication_machine_from_store, StoreSession,
};
use ironhorse_snapshot::publication::{
    Effect, PublicationHead, PublicationId, PublicationMetadata, PublicationProfile,
    PublicationRequest, PublicationSnapshot, Reconciliation,
};
use ironhorse_snapshot::store::{HeapStore, StoreError, STORE_SCHEMA_VERSION};
use ironhorse_snapshot::{Signature, Version};
use ironhorse_vm::{
    cost_table, parse_symbols, DeliveryControl, DeliveryError, DeliveryLimits, DeliveryOutcome,
    DeliveryQuota, DeliveryReceipt, Halt, Interp, MATH_PROVIDER,
};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

const SLOTS: u32 = 1_000_000;
const CHUNKS: usize = 256 * 1024 * 1024;
const MAX_FUEL: u64 = u64::MAX >> 16;

/// Admission and retention limits for one unpublished group. Changing a limit
/// requires a fresh history because it can change the outcome of an input.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub max_inputs: u64,
    pub max_journal_bytes: u64,
    pub max_output_records: usize,
    pub max_output_bytes: usize,
    pub max_recovery_work: u128,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_inputs: 256,
            max_journal_bytes: 1024 * 1024,
            max_output_records: 4096,
            max_output_bytes: 128 * 1024 * 1024,
            max_recovery_work: 1 << 51,
        }
    }
}

#[derive(Debug)]
pub enum Error {
    Rejected(&'static str),
    Capacity(&'static str),
    Fuel {
        attempted_raw: Option<u64>,
        attempted_whole: Option<u64>,
        last_settled_raw: u64,
        remaining: u64,
    },
    Quota {
        resource: DeliveryQuota,
        limit: u64,
        receipt: DeliveryReceipt,
    },
    Cancelled,
    TimedOut,
    HostAllocation,
    Engine(&'static str),
    Store(StoreError),
    Recovery {
        cause: Box<Error>,
        restore: Box<Error>,
    },
    Unresolved,
}

impl From<StoreError> for Error {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

struct Entry {
    code: Vec<u8>,
    symbols: Vec<u8>,
}

fn field(hash: &mut Sha256, bytes: &[u8]) {
    hash.update((bytes.len() as u64).to_be_bytes());
    hash.update(bytes);
}

impl Entry {
    fn compile(source: &str) -> Result<Self, Error> {
        let (code, symbols) = compile_atoms_goal(source, Goal::Script, true)
            .map_err(|_| Error::Rejected("invalid strict Script"))?;
        Ok(Self { code, symbols })
    }

    fn bind(&self, hash: &mut Sha256) {
        field(hash, &self.code);
        field(hash, &self.symbols);
    }
}

/// An immutable catalog built by the trusted fixture owner before boot.
pub struct Program {
    boot: Entry,
    entries: BTreeMap<String, Entry>,
    tag: u32,
    identity: PublicationProfile,
}

impl Program {
    pub fn compile(scripts: &[(&str, &str)], tag: u32) -> Result<Self, Error> {
        Self::compile_for_schedule(scripts, tag, env!("IH_M3_SCHEDULE"))
    }

    fn compile_for_schedule(
        scripts: &[(&str, &str)],
        tag: u32,
        schedule: &str,
    ) -> Result<Self, Error> {
        let boot = Entry::compile("lockdown();")?;
        let mut entries = BTreeMap::new();
        for &(name, source) in scripts {
            if name.is_empty() || !name.is_ascii() || entries.contains_key(name) {
                return Err(Error::Rejected("missing, duplicate or non-ASCII entry"));
            }
            entries.insert(name.to_owned(), Entry::compile(source)?);
        }
        let mut hash = Sha256::new();
        hash.update(b"IH-M3-1/strict-Script/lockdown/no-compiler/emit-u32/16.16-floor");
        hash.update(tag.to_be_bytes());
        hash.update(SLOTS.to_be_bytes());
        hash.update((CHUNKS as u64).to_be_bytes());
        hash.update(Interp::boot_fingerprint());
        hash.update(Version::current().encode());
        hash.update(STORE_SCHEMA_VERSION.to_be_bytes());
        field(&mut hash, MATH_PROVIDER.as_bytes());
        field(&mut hash, cost_table::COST_TABLE_VERSION.as_bytes());
        hash.update(cost_table::digest());
        field(&mut hash, schedule.as_bytes());
        field(
            &mut hash,
            include_bytes!("../../engine/spec/nodes/native-delivery-accounting.md"),
        );
        field(
            &mut hash,
            include_bytes!("../../engine/spec/nodes/native-uint8array-harden.md"),
        );
        boot.bind(&mut hash);
        for (name, entry) in &entries {
            field(&mut hash, name.as_bytes());
            entry.bind(&mut hash);
        }
        Ok(Self {
            boot,
            entries,
            tag,
            identity: hash.finalize().into(),
        })
    }

    pub fn profile(&self) -> PublicationProfile {
        self.profile_for(Limits::default())
    }

    pub fn profile_for(&self, limits: Limits) -> PublicationProfile {
        let mut hash = Sha256::new();
        hash.update(self.identity);
        hash.update(limits.max_inputs.to_be_bytes());
        hash.update(limits.max_journal_bytes.to_be_bytes());
        hash.update((limits.max_output_records as u64).to_be_bytes());
        hash.update((limits.max_output_bytes as u64).to_be_bytes());
        hash.update(limits.max_recovery_work.to_be_bytes());
        hash.finalize().into()
    }

    fn boot(&self) -> Result<Interp, Error> {
        let mut vm = Interp::new();
        vm.set_slot_ceiling(SLOTS)
            .map_err(|_| Error::Engine("slot ceiling"))?;
        vm.set_chunk_ceiling(CHUNKS)
            .map_err(|_| Error::Engine("chunk ceiling"))?;
        vm.link_intrinsics(&parse_symbols(&self.boot.symbols));
        vm.install_native_delivery_emit(self.tag)
            .map_err(|_| Error::Engine("emit binding"))?;
        if !vm.run(&self.boot.code).completed || !vm.is_quiescent() {
            return Err(Error::Engine("lockdown"));
        }
        Ok(vm)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct GroupUsage {
    pub inputs: u64,
    pub journal_bytes: u64,
    pub output_records: usize,
    pub output_bytes: usize,
    pub recovery_reserve: u128,
    pub recovery_spent: u128,
    pub recovery_attempts: u64,
    pub replay_executions: u64,
    pub replay_raw: u128,
    pub replay_gross_raw: u128,
    pub replay_dispatches: u128,
    pub recovery_elapsed: Duration,
}

struct Staged {
    name: String,
    limits: DeliveryLimits,
    outcome: DeliveryOutcome,
}

enum Submitted {
    Publish(PublicationRequest),
    Dispose(PublicationHead, Vec<u8>),
}

pub struct DeliveryMachine<S> {
    store: S,
    program: Program,
    limits: Limits,
    profile: PublicationProfile,
    session: Option<StoreSession>,
    head: PublicationHead,
    frontier: u64,
    journal: Vec<Staged>,
    usage: GroupUsage,
    last_failed_recovery: Option<GroupUsage>,
    submitted: Option<Submitted>,
}

fn arena_units() -> u128 {
    u128::from(SLOTS) * u128::from(Version::current().slot_width) + CHUNKS as u128
}

fn signature(profile: PublicationProfile) -> Signature {
    Signature::new(format!("IH-M3-1/{}", hex::encode(profile)))
}

fn copy_transaction(bytes: &[u8]) -> Result<Vec<u8>, Error> {
    let mut transaction = Vec::new();
    transaction
        .try_reserve_exact(bytes.len())
        .map_err(|_| Error::HostAllocation)?;
    transaction.extend_from_slice(bytes);
    Ok(transaction)
}

enum ExecuteError {
    UnchangedAdmission,
    Other(Error),
}

fn execute(
    vm: &mut Interp,
    entry: &Entry,
    limits: DeliveryLimits,
    control: DeliveryControl,
) -> Result<DeliveryOutcome, ExecuteError> {
    let execution = vm
        .relink_native_delivery(&entry.code, &parse_symbols(&entry.symbols))
        .and_then(|code| vm.run_native_delivery_controlled(code.into(), limits, control));
    match execution {
        Err(DeliveryError::DispatchLimit { .. }) => Err(Error::Engine("dispatch bound exceeded")),
        Err(DeliveryError::Cancelled) => Err(Error::Cancelled),
        Err(DeliveryError::TimedOut) => Err(Error::TimedOut),
        Ok(outcome) => Ok(outcome),
        Err(DeliveryError::UnchangedAdmission(_)) => {
            return Err(ExecuteError::UnchangedAdmission);
        }
        Err(DeliveryError::Admission(_)) => Err(Error::Rejected("VM entry refused")),
        Err(DeliveryError::Fuel {
            attempted_raw,
            attempted_whole,
            last_settled_raw,
        }) => Err(Error::Fuel {
            attempted_raw,
            attempted_whole,
            last_settled_raw,
            remaining: 0,
        }),
        Err(DeliveryError::Quota {
            resource,
            limit,
            receipt,
        }) => Err(Error::Quota {
            resource,
            limit,
            receipt,
        }),
        Err(DeliveryError::Operational(Halt::HostAllocationFailed)) => Err(Error::HostAllocation),
        Err(DeliveryError::Operational(
            Halt::EngineInvariant(label) | Halt::NotImplemented(label),
        )) => Err(Error::Engine(label)),
        Err(DeliveryError::Operational(_)) => Err(Error::Engine("native delivery failed")),
    }
    .map_err(ExecuteError::Other)
}

impl<S: HeapStore> DeliveryMachine<S> {
    pub fn create(
        mut store: S,
        program: Program,
        limits: Limits,
        transaction: &[u8],
    ) -> Result<Self, Error> {
        let profile = program.profile_for(limits);
        let session = begin_publication_store_session(
            program.boot()?,
            &signature(profile),
            &mut store,
            profile,
            transaction,
        )
        .map_err(|(_, error)| Error::Store(error))?;
        let snapshot = store.read_publication_metadata(profile)?;
        Self::open(store, program, limits, session, snapshot)
    }

    pub fn resume(store: S, program: Program, limits: Limits) -> Result<Self, Error> {
        let profile = program.profile_for(limits);
        let (session, snapshot) =
            resume_publication_machine_from_store(&store, &signature(profile), profile)?;
        Self::open(store, program, limits, session, snapshot)
    }

    fn open(
        store: S,
        program: Program,
        limits: Limits,
        session: StoreSession,
        snapshot: PublicationMetadata,
    ) -> Result<Self, Error> {
        let profile = program.profile_for(limits);
        snapshot.check_profile(profile)?;
        snapshot.check_heap(session.token())?;
        if session.machine().native_delivery_emit_tag() != Some(program.tag) {
            return Err(Error::Rejected("mismatched emit binding"));
        }
        if snapshot.frontier != session.cranks() {
            return Err(Error::Engine("frontier mismatch"));
        }
        let usage = Self::baseline(&store, &snapshot)?;
        Ok(Self {
            store,
            program,
            limits,
            profile,
            session: Some(session),
            head: snapshot.head,
            frontier: snapshot.frontier,
            journal: Vec::new(),
            usage,
            last_failed_recovery: None,
            submitted: None,
        })
    }

    // Price reconstruction separately from guest execution. Charge the encoded
    // baseline, both consistent publication reads, and the bounded replay ledger.
    fn baseline(store: &S, snapshot: &PublicationMetadata) -> Result<GroupUsage, Error> {
        let manifest = store.manifest()?;
        snapshot.check_heap(manifest.token)?;
        let encoded = 1
            + u128::from(manifest.chunk_len)
            + u128::from(manifest.slot_count) * u128::from(manifest.version.slot_width)
            + u128::from(manifest.free_len) * 4
            + store.read_small_state()?.len() as u128;
        // One full read and one validation pass. Reserve both arenas for
        // materializing the interpreter, including boot/root reconstruction.
        // Two control reads bracket the restore.
        let units = 2 * encoded + arena_units() + 2 * (snapshot.transaction.len() as u128 + 512);
        Ok(GroupUsage {
            recovery_reserve: units,
            ..GroupUsage::default()
        })
    }

    pub fn usage(&self) -> GroupUsage {
        self.usage
    }

    /// Usage of the most recent group discarded after private replay failed.
    pub fn last_failed_recovery(&self) -> Option<GroupUsage> {
        self.last_failed_recovery
    }

    /// Dropping a group, including by extracting its store, never publishes it.
    pub fn into_store(self) -> S {
        self.store
    }

    fn ready(&self) -> Result<(), Error> {
        if self.submitted.is_some() {
            return Err(Error::Unresolved);
        }
        if self.session.is_none() {
            return Err(Error::Engine("resume required"));
        }
        Ok(())
    }

    pub fn committed(&self) -> Result<PublicationSnapshot, Error> {
        self.ready()?;
        Ok(self.store.read_publication(self.profile)?)
    }

    fn reset(&mut self) -> Result<(), Error> {
        self.session = None;
        self.journal.clear();
        self.usage = GroupUsage::default();
        let (session, snapshot) = resume_publication_machine_from_store(
            &self.store,
            &signature(self.profile),
            self.profile,
        )?;
        if snapshot.frontier != session.cranks() {
            return Err(Error::Engine("frontier mismatch"));
        }
        if session.machine().native_delivery_emit_tag() != Some(self.program.tag) {
            return Err(Error::Rejected("mismatched emit binding"));
        }
        self.head = snapshot.head;
        self.frontier = snapshot.frontier;
        self.usage = Self::baseline(&self.store, &snapshot)?;
        self.session = Some(session);
        Ok(())
    }

    fn reset_after_error(&mut self, cause: Error) -> Error {
        match self.reset() {
            Ok(()) => cause,
            Err(restore) => Error::Recovery {
                cause: Box::new(cause),
                restore: Box::new(restore),
            },
        }
    }

    pub fn abort(&mut self) -> Result<(), Error> {
        self.ready()?;
        self.reset()
    }

    fn reconstruct(&mut self) -> Result<(), Error> {
        self.session = None;
        self.usage.recovery_spent += self.usage.recovery_reserve;
        self.usage.recovery_attempts += 1;
        let start = Instant::now();
        let result = self.replay();
        self.usage.recovery_elapsed += start.elapsed();
        match result {
            Ok(session) => {
                self.session = Some(session);
                Ok(())
            }
            Err(cause) => {
                self.last_failed_recovery = Some(self.usage);
                Err(self.reset_after_error(cause))
            }
        }
    }

    fn replay(&mut self) -> Result<StoreSession, Error> {
        // Check the head before decoding *any* heap body. The new history
        // might be much larger than the one covered by this reservation.
        let snapshot = self.store.read_publication_metadata(self.profile)?;
        snapshot.check_head(self.head)?;
        let mut session = resume_publication_at(&self.store, &signature(self.profile), &snapshot)?;
        if session.machine().native_delivery_emit_tag() != Some(self.program.tag) {
            return Err(Error::Rejected("mismatched emit binding"));
        }
        if snapshot.frontier != self.frontier || session.cranks() != self.frontier {
            return Err(Error::Engine("displaced frontier"));
        }
        for step in &self.journal {
            self.usage.replay_executions += 1;
            let replay = execute(
                session.machine_mut(),
                &self.program.entries[&step.name],
                step.limits,
                DeliveryControl {
                    max_dispatches: Some(step.outcome.dispatched),
                    ..DeliveryControl::default()
                },
            )
            .map_err(|error| match error {
                ExecuteError::UnchangedAdmission
                | ExecuteError::Other(
                    Error::Rejected(_) | Error::Fuel { .. } | Error::Quota { .. },
                ) => Error::Engine("prefix replay failed"),
                ExecuteError::Other(error) => error,
            })?;
            self.usage.replay_raw += u128::from(replay.receipt.raw);
            self.usage.replay_gross_raw += replay.gross_raw;
            self.usage.replay_dispatches += u128::from(replay.dispatched);
            if replay != step.outcome {
                return Err(Error::Engine("prefix replay diverged"));
            }
        }
        Ok(session)
    }

    pub fn deliver(
        &mut self,
        ordinal: u64,
        name: &str,
        fuel: u64,
    ) -> Result<DeliveryReceipt, Error> {
        self.deliver_controlled(ordinal, name, fuel, DeliveryControl::default())
    }

    /// Cancellation and timeout invalidate the entire unpublished group.
    pub fn deliver_controlled(
        &mut self,
        ordinal: u64,
        name: &str,
        fuel: u64,
        control: DeliveryControl,
    ) -> Result<DeliveryReceipt, Error> {
        self.ready()?;
        if self
            .frontier
            .checked_add(self.usage.inputs)
            .and_then(|n| n.checked_add(1))
            != Some(ordinal)
        {
            return Err(Error::Rejected("wrong input position"));
        }
        let entry = self
            .program
            .entries
            .get(name)
            .ok_or(Error::Rejected("unknown entry"))?;
        if fuel > MAX_FUEL {
            return Err(Error::Rejected("unrepresentable fuel"));
        }
        let mut next = self.usage;
        if next.inputs >= self.limits.max_inputs {
            return Err(Error::Capacity("input count"));
        }
        // Logical journal encoding: name length, name, fuel, two quota remainders,
        // completion byte, raw/whole/remaining, record count, dispatch count
        // and gross raw work. Payloads live once in the outbox quota.
        let journal = 89 + name.len() as u64;
        if journal > self.limits.max_journal_bytes - next.journal_bytes {
            return Err(Error::Capacity("journal bytes"));
        }
        if next.recovery_reserve > self.limits.max_recovery_work - next.recovery_spent {
            return Err(Error::Capacity("recovery work"));
        }
        let limits = DeliveryLimits {
            fuel,
            max_output_records: self.limits.max_output_records - next.output_records,
            max_output_bytes: self.limits.max_output_bytes - next.output_bytes,
        };
        // Ensure staging cannot fail after guest execution.
        self.journal
            .try_reserve(1)
            .map_err(|_| Error::HostAllocation)?;
        let mut staged_name = String::new();
        staged_name
            .try_reserve_exact(name.len())
            .map_err(|_| Error::HostAllocation)?;
        staged_name.push_str(name);
        let outcome = match execute(
            self.session.as_mut().unwrap().machine_mut(),
            entry,
            limits,
            control,
        ) {
            Ok(outcome) => outcome,
            Err(ExecuteError::UnchangedAdmission) => {
                return Err(Error::Rejected("VM entry refused"))
            }
            Err(ExecuteError::Other(
                error @ (Error::Fuel { .. } | Error::Quota { .. } | Error::Rejected(_)),
            )) => {
                self.reconstruct()?;
                return Err(error);
            }
            Err(ExecuteError::Other(error)) => return Err(self.reset_after_error(error)),
        };
        next.inputs += 1;
        next.journal_bytes += journal;
        next.output_records += outcome.outputs.len();
        let payload: usize = outcome.outputs.iter().map(|e| e.bytes.len()).sum();
        next.output_bytes += payload;
        // Gross work includes temporary charges that net guest fuel
        // omits. Independently bound the dispatch loop, the arena scan and
        // scratch footprint, the 16-bit symbol-table relink search, and
        // copying plus comparison of the entire permitted output.
        next.recovery_reserve += outcome.gross_raw.div_ceil(65536)
            + u128::from(outcome.dispatched)
            + arena_units()
            + u128::from(journal)
            + 2 * entry.code.len() as u128
            + (1 + u128::from(u16::MAX)) * entry.symbols.len() as u128
            + 2 * (12 * limits.max_output_records as u128 + limits.max_output_bytes as u128);
        if next.recovery_reserve > self.limits.max_recovery_work - next.recovery_spent {
            self.reconstruct()?;
            return Err(Error::Capacity("extended recovery work"));
        }
        let receipt = outcome.receipt;
        self.journal.push(Staged {
            name: staged_name,
            limits,
            outcome,
        });
        self.usage = next;
        Ok(receipt)
    }

    /// Submit a nonempty prefix once. The consumer binds its source cursor in
    /// transaction and supplies a fresh ID for every new attempt.
    pub fn publish(&mut self, id: PublicationId, transaction: &[u8]) -> Result<(), Error> {
        self.ready()?;
        if self.journal.is_empty() {
            return Err(Error::Rejected("empty group"));
        }
        let mut hash = Sha256::new();
        hash.update(self.profile);
        hash.update(self.frontier.to_be_bytes());
        let transaction = copy_transaction(transaction)?;
        let mut effects = Vec::new();
        effects
            .try_reserve_exact(self.usage.output_records)
            .map_err(|_| Error::HostAllocation)?;
        for step in self.journal.drain(..) {
            field(&mut hash, step.name.as_bytes());
            hash.update(step.limits.fuel.to_be_bytes());
            hash.update(step.outcome.receipt.raw.to_be_bytes());
            hash.update([step.outcome.completion as u8]);
            hash.update((step.outcome.outputs.len() as u64).to_be_bytes());
            effects.extend(step.outcome.outputs.into_iter().map(|e| Effect {
                tag: e.tag,
                bytes: e.bytes,
            }));
        }
        let request = PublicationRequest {
            expected: self.head,
            profile: self.profile,
            id,
            input_count: self.usage.inputs,
            input_digest: hash.finalize().into(),
            effects,
            transaction,
        };
        let session = self.session.as_mut().unwrap();
        session.set_cranks(self.frontier + self.usage.inputs);
        let result = checkpoint_publication_to_store(
            session,
            &signature(self.profile),
            &mut self.store,
            &request,
        );
        self.finish(result, Submitted::Publish(request))
    }

    pub fn dispose(&mut self, batch: PublicationHead, transaction: &[u8]) -> Result<(), Error> {
        self.ready()?;
        if !self.journal.is_empty() {
            return Err(Error::Rejected("resolve live group first"));
        }
        let transaction = copy_transaction(transaction)?;
        let result = self
            .store
            .dispose_publication(self.profile, self.head, batch, &transaction);
        self.finish(result, Submitted::Dispose(batch, transaction))
    }

    fn finish(&mut self, result: Result<(), StoreError>, attempt: Submitted) -> Result<(), Error> {
        match result {
            Err(StoreError::PublicationUncertain(_)) => {
                self.submitted = Some(attempt);
                Err(Error::Unresolved)
            }
            Err(error) => Err(self.reset_after_error(Error::Store(error))),
            Ok(()) => {
                self.submitted = Some(attempt);
                match self.reconcile(true) {
                    Ok(Reconciliation::Committed) => Ok(()),
                    _ => Err(Error::Unresolved),
                }
            }
        }
    }

    /// Only assert settlement after rollback, writer termination, or an
    /// equivalent guarantee that the original write can no longer take effect.
    pub fn reconcile(&mut self, writer_settled: bool) -> Result<Reconciliation, Error> {
        let attempt = self
            .submitted
            .as_ref()
            .ok_or(Error::Rejected("no submission"))?;
        let snapshot = self.store.read_publication(self.profile)?;
        let decision = match attempt {
            Submitted::Publish(request) => snapshot.reconcile(request, writer_settled),
            Submitted::Dispose(batch, data) => {
                snapshot.reconcile_disposition(self.head, *batch, data, writer_settled)
            }
        };
        if decision != Reconciliation::Unresolved {
            // An acknowledged commit advances the existing session in place.
            // If its reply went missing, only the durable machine is authoritative.
            if decision == Reconciliation::Committed
                && self.session.as_ref().is_some_and(|session| {
                    session.token() == snapshot.head.heap && session.cranks() == snapshot.frontier
                })
            {
                self.usage = Self::baseline(&self.store, &snapshot)?;
                self.head = snapshot.head;
                self.frontier = snapshot.frontier;
            } else {
                self.reset()?;
            }
            self.submitted = None;
        }
        Ok(decision)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ironhorse_snapshot::store::MemoryStore;

    #[test]
    fn changed_charging_points_refuse_restore_with_identical_weights() {
        let scripts = [("a", "0;")];
        let p = Program::compile(&scripts, 7).unwrap();
        let profile = p.profile();
        let m = DeliveryMachine::create(MemoryStore::new(), p, Limits::default(), b"").unwrap();
        // Only the digest of the charging implementation changes. Same
        // weight table, bytecode, symbols, bindings, limits and formats.
        let changed = Program::compile_for_schedule(&scripts, 7, "different-check-point").unwrap();
        assert_ne!(profile, changed.profile());
        assert!(DeliveryMachine::resume(m.into_store(), changed, Limits::default()).is_err());
    }

    #[test]
    fn publication_host_reserve_refusal_keeps_the_staged_prefix() {
        let program = Program::compile(&[("a", "emit(new Uint8Array([41]));")], 7).unwrap();
        let mut machine =
            DeliveryMachine::create(MemoryStore::new(), program, Limits::default(), b"").unwrap();
        let original = machine.committed().unwrap();
        machine.deliver(1, "a", 100_000).unwrap();

        // Force a capacity error without relying on allocator overcommit or
        // available memory. The prefix must remain available for publication.
        let output_records = machine.usage.output_records;
        machine.usage.output_records = usize::MAX;
        assert!(matches!(
            machine.publish([1; 16], b"one"),
            Err(Error::HostAllocation)
        ));
        assert_eq!(machine.committed().unwrap(), original);
        machine.usage.output_records = output_records;
        machine.publish([2; 16], b"one").unwrap();
        let committed = machine.committed().unwrap();
        assert_eq!(committed.frontier, 1);
        assert_eq!(committed.pending[0].effects[0].bytes, [41]);
    }

    #[test]
    fn replay_detects_a_changed_receipt_or_effect() {
        enum Corruption {
            Receipt,
            Effect,
            Allowance,
        }
        for change in [
            Corruption::Receipt,
            Corruption::Effect,
            Corruption::Allowance,
        ] {
            let p = Program::compile(
                &[
                    ("a", "emit(new Uint8Array([41]));"),
                    ("b", "for (;;) {}"),
                    ("fresh", "emit(new Uint8Array([99]));"),
                ],
                7,
            )
            .unwrap();
            let mut m =
                DeliveryMachine::create(MemoryStore::new(), p, Limits::default(), b"").unwrap();
            let original = m.committed().unwrap();
            let original_reserve = m.usage().recovery_reserve;
            assert!(m.last_failed_recovery().is_none());
            m.deliver(1, "a", 100_000).unwrap();
            let expected = match change {
                Corruption::Receipt => {
                    m.journal[0].outcome.receipt.raw ^= 1;
                    "prefix replay diverged"
                }
                Corruption::Effect => {
                    m.journal[0].outcome.outputs[0].bytes[0] ^= 1;
                    "prefix replay diverged"
                }
                Corruption::Allowance => {
                    m.journal[0].limits.fuel = 0;
                    "prefix replay failed"
                }
            };
            assert!(matches!(
                m.deliver(2, "b", 20),
                Err(Error::Engine(reason)) if reason == expected
            ));
            let failed = m.last_failed_recovery().unwrap();
            assert_eq!(failed.recovery_attempts, 1);
            assert!(failed.recovery_spent > 0);
            assert_eq!(failed.replay_executions, 1);
            assert_eq!(failed.inputs, 1);
            assert_eq!(failed.output_records, 1);
            let live = m.usage();
            assert_eq!(live.inputs, 0);
            assert_eq!(live.journal_bytes, 0);
            assert_eq!(live.output_records, 0);
            assert_eq!(live.output_bytes, 0);
            assert_eq!(live.recovery_reserve, original_reserve);
            assert_eq!(live.recovery_attempts, 0);
            assert_eq!(live.recovery_spent, 0);
            assert!(matches!(
                m.publish([1; 16], b"invalid"),
                Err(Error::Rejected("empty group"))
            ));
            assert_eq!(m.committed().unwrap(), original);
            assert!(original.pending.is_empty());

            m.deliver(original.frontier + 1, "fresh", 100_000).unwrap();
            m.publish([2; 16], b"fresh cursor").unwrap();
            let fresh = m.committed().unwrap();
            assert_eq!(fresh.frontier, original.frontier + 1);
            assert_eq!(fresh.pending.len(), 1);
            assert_eq!(fresh.pending[0].effects.len(), 1);
            assert_eq!(fresh.pending[0].effects[0].bytes, [99]);
            assert_eq!(
                m.last_failed_recovery().unwrap().recovery_spent,
                failed.recovery_spent
            );
        }
    }
}
