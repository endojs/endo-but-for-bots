//! One process, one persistent Ironhorse heap. No XS or Endor dependency.
#![forbid(unsafe_code)]

use ironhorse_checkpoint_policy::{decide, Action, Event, Mode};
use ironhorse_snapshot::{
    machine::{
        begin_store_session, checkpoint_to_store, resume_from_store, resume_from_store_lazy,
        StoreFault, StoreSession,
    },
    store::{migrate_store, mint_token, CommitToken, CommitTokenSource, RandomTokens, StoreError},
    Signature,
};
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::{parse_symbols, CompiledSource, Interp, SourceCompileError, SourceCompiler};
use serde_json::{json, Value};
use std::{
    cell::RefCell,
    fs::{File, OpenOptions},
    io::{self, BufRead, Read, Write},
    path::{Path, PathBuf},
    rc::Rc,
};

struct Compiler;
impl SourceCompiler for Compiler {
    fn compile_source(
        &self,
        source: &str,
        strict: bool,
        raw_budget: u64,
        charge: &mut dyn FnMut(u64) -> bool,
    ) -> Result<CompiledSource, SourceCompileError> {
        match ironhorse_compile::compile_atoms_budgeted_firewalled(
            source,
            ironhorse_compile::Goal::Eval,
            strict,
            raw_budget,
            charge,
        ) {
            Ok(compiled) => Ok(ironhorse_vm::CompiledSource {
                bytecode: compiled.bytecode,
                symbols: compiled.symbols,
                parse_meter_raw: compiled.parse_meter_raw,
                parse_computrons: compiled.parse_computrons,
            }),
            Err(ironhorse_compile::CompileError::MeterAbort) => {
                Err(ironhorse_vm::SourceCompileError::MeterAbort)
            }
            // A caught compiler panic is an engine fault, not a coverage
            // gap (architecture finding F063).
            Err(ironhorse_compile::CompileError::Invariant(detail)) => {
                Err(ironhorse_vm::SourceCompileError::Invariant(detail))
            }
            Err(ironhorse_compile::CompileError::Parse(error)) => match error.kind {
                ironhorse_compile::ParseErrorKind::Lex(ironhorse_compile::LexError {
                    kind: ironhorse_compile::LexErrorKind::RegExpResourceLimit,
                    ..
                }) => Err(ironhorse_vm::SourceCompileError::HeapExhausted),
                ironhorse_compile::ParseErrorKind::Lex(ironhorse_compile::LexError {
                    kind: ironhorse_compile::LexErrorKind::RegExpHostAllocationFailed,
                    ..
                }) => Err(ironhorse_vm::SourceCompileError::HostAllocationFailed),
                ironhorse_compile::ParseErrorKind::Lex(ironhorse_compile::LexError {
                    kind: ironhorse_compile::LexErrorKind::RegExpBudgetExceeded,
                    ..
                }) => Err(ironhorse_vm::SourceCompileError::MeterAbort),
                ironhorse_compile::ParseErrorKind::Unsupported => Err(
                    ironhorse_vm::SourceCompileError::Unsupported(error.to_string()),
                ),
                _ => Err(ironhorse_vm::SourceCompileError::Syntax(error.message)),
            },
        }
    }

    fn compile_source_units(
        &self,
        source: &[u16],
        strict: bool,
        raw_budget: u64,
        charge: &mut dyn FnMut(u64) -> bool,
    ) -> Result<CompiledSource, SourceCompileError> {
        match ironhorse_compile::compile_atoms_units_budgeted_firewalled(
            source,
            ironhorse_compile::Goal::Eval,
            strict,
            raw_budget,
            charge,
        ) {
            Ok(compiled) => Ok(ironhorse_vm::CompiledSource {
                bytecode: compiled.bytecode,
                symbols: compiled.symbols,
                parse_meter_raw: compiled.parse_meter_raw,
                parse_computrons: compiled.parse_computrons,
            }),
            Err(ironhorse_compile::CompileError::MeterAbort) => {
                Err(ironhorse_vm::SourceCompileError::MeterAbort)
            }
            // A caught compiler panic is an engine fault, not a coverage
            // gap (architecture finding F063).
            Err(ironhorse_compile::CompileError::Invariant(detail)) => {
                Err(ironhorse_vm::SourceCompileError::Invariant(detail))
            }
            Err(ironhorse_compile::CompileError::Parse(error)) => match error.kind {
                ironhorse_compile::ParseErrorKind::Lex(ironhorse_compile::LexError {
                    kind: ironhorse_compile::LexErrorKind::RegExpResourceLimit,
                    ..
                }) => Err(ironhorse_vm::SourceCompileError::HeapExhausted),
                ironhorse_compile::ParseErrorKind::Lex(ironhorse_compile::LexError {
                    kind: ironhorse_compile::LexErrorKind::RegExpHostAllocationFailed,
                    ..
                }) => Err(ironhorse_vm::SourceCompileError::HostAllocationFailed),
                ironhorse_compile::ParseErrorKind::Lex(ironhorse_compile::LexError {
                    kind: ironhorse_compile::LexErrorKind::RegExpBudgetExceeded,
                    ..
                }) => Err(ironhorse_vm::SourceCompileError::MeterAbort),
                ironhorse_compile::ParseErrorKind::Unsupported => Err(
                    ironhorse_vm::SourceCompileError::Unsupported(error.to_string()),
                ),
                _ => Err(ironhorse_vm::SourceCompileError::Syntax(error.message)),
            },
        }
    }
}

/// Compile and execute a source unit, including its promise jobs. The caller
/// chooses the collection boundary; outbound extraction is a trusted read that
/// allocates only unregistered bridge temporaries, reclaimed by the next crank.
fn run_source(session: &mut StoreSession, source: &str, budget: u64) -> Result<String, String> {
    let m = session.machine_mut();
    let ceiling = (m.meter_index() >> 16).saturating_add(budget);
    m.rearm_meter(
        budget.clamp(1, 1000),
        Box::new(move |spent| spent <= ceiling),
    );
    let raw_budget = budget
        .saturating_mul(1 << 16)
        .min(u64::MAX - m.meter_index());
    let mut charge = |raw| m.charge_compilation(raw);
    let meter = ironhorse_compile::ParseMeter::with_charge_callback(raw_budget, &mut charge);
    let compiled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        ironhorse_compile::compile_atoms_goal_with_meter(
            source,
            ironhorse_compile::Goal::Script,
            false,
            meter.clone(),
        )
    }))
    .map_err(|payload| {
        if payload.is::<StoreFault>() {
            std::panic::resume_unwind(payload);
        }
        "guest crank halted: Panic during compilation".to_string()
    });
    // Refusal takes precedence even if a compiler error or unwind follows it.
    if meter.exhausted() {
        return Err("guest crank halted: MeterAbort during compilation".into());
    }
    let (code, symbols) = compiled?.map_err(|e| match e.kind {
        ironhorse_compile::ParseErrorKind::Lex(ironhorse_compile::LexError {
            kind: ironhorse_compile::LexErrorKind::RegExpResourceLimit,
            ..
        }) => "guest crank halted: HeapExhausted during compilation".to_string(),
        ironhorse_compile::ParseErrorKind::Lex(ironhorse_compile::LexError {
            kind: ironhorse_compile::LexErrorKind::RegExpHostAllocationFailed,
            ..
        }) => format!(
            "{} during compilation",
            crank_halted(&ironhorse_vm::Halt::HostAllocationFailed)
        ),
        ironhorse_compile::ParseErrorKind::Lex(ironhorse_compile::LexError {
            kind: ironhorse_compile::LexErrorKind::RegExpBudgetExceeded,
            ..
        })
        | ironhorse_compile::ParseErrorKind::MeterLimit => {
            "guest crank halted: MeterAbort during compilation".to_string()
        }
        _ => e.to_string(),
    })?;
    drop(meter);
    let names = parse_symbols(&symbols);
    m.set_source_compiler(Rc::new(Compiler));
    let code = if m.program_symbol_names().is_empty() {
        m.link_intrinsics(&names);
        code
    } else {
        m.relink_crank(&code, &names)
            .map_err(|e| format!("relink: {e:?}"))?
    };
    let outcome = m.run(&code);
    if !outcome.completed {
        return Err(crank_halted(&outcome.halt));
    }
    Ok(outcome.result)
}

fn eval(session: &mut StoreSession, source: &str, budget: u64) -> Result<String, String> {
    let result = run_source(session, source, budget)?;
    // Never collect after a halt. Recovery replays from the last image.
    sweep_and_notify(session.machine_mut(), budget)?;
    Ok(result)
}

/// One host request dispatches, drains promise jobs, collects, and runs every
/// finalizer round before taking outbound. The trusted bootstrap's outbox holds
/// only JSON-parsed frame data: reading it cannot expose guest getters or
/// register finalizers. Its temporary array/string need no second collection.
/// Keep extraction's budget distinct, as it was in the two-request protocol.
fn deliver(
    session: &mut StoreSession,
    source: &str,
    budget: u64,
    drain_budget: u64,
) -> Result<String, String> {
    eval(session, source, budget)?;
    run_source(
        session,
        "JSON.stringify(thixotropeTakeOutbound())",
        drain_budget,
    )
}

/// The fatal message for a crank that did not complete. Every such crank is
/// fatal: the worker reports it and exits before `checkpoint_to_store`, so
/// nothing the crank did is committed. A host failure
/// (`Halt::HostAllocationFailed`) is named apart from the program's own
/// halts because it is not one: the host must not record it as the crank's
/// outcome, but restore the last commit in a fresh worker and re-drive the
/// crank there.
fn crank_halted(halt: &ironhorse_vm::Halt) -> String {
    if halt.is_host_failure() {
        format!("host failure, crank not committed: {halt:?}; restore in a fresh worker")
    } else {
        format!("guest crank halted: {halt:?}")
    }
}

/// Reclaim the completed crank's garbage, run the cleanup callbacks the sweep
/// flagged, and sweep again while their own garbage flags more.
///
/// The sweep nulls dead `WeakRef` targets and flags the registries that held
/// them; the callbacks are guest code, so they run as a crank of their own
/// here, before this delivery's outbound is taken, rather than at the end of
/// the next crank's drain. An OCapN peer's finalizers therefore send their gc
/// frames with the delivery that freed the imports, and no image taken between
/// deliveries carries a pending cleanup. Both steps happen at points a replay
/// reaches identically. The rounds share one crank budget, armed before the
/// first, so a cascade that never ends exhausts it as a crank that never ends
/// would; and since the sweep itself is unmetered, the rounds are counted too,
/// so a cascade of callbacks too cheap to spend the budget cannot buy itself a
/// collection per round for long.
fn sweep_and_notify(m: &mut Interp, budget: u64) -> Result<(), String> {
    let mut armed = false;
    for round in 0.. {
        m.collect_garbage()
            .map_err(|e| format!("guest crank halted: {e}"))?;
        if !m.finalization_cleanup_pending() {
            return Ok(());
        }
        if round == FINALIZATION_ROUNDS {
            return Err(format!(
                "guest crank halted: finalization cascade exceeded {FINALIZATION_ROUNDS} rounds"
            ));
        }
        if !armed {
            let ceiling = (m.meter_index() >> 16).saturating_add(budget);
            m.rearm_meter(
                budget.clamp(1, 1000),
                Box::new(move |spent| spent <= ceiling),
            );
            armed = true;
        }
        let outcome = m.notify_finalizations();
        if !outcome.completed {
            return Err(crank_halted(&outcome.halt));
        }
    }
    unreachable!("the round counter is unbounded")
}

/// Sweep-and-notify rounds a delivery may take before its cascade is halted.
/// An OCapN peer's finalizers free nothing registered, so a real cascade is a
/// round or two; a guest whose callbacks register the next doomed object on
/// every round is spending the host's collector, not its own budget.
const FINALIZATION_ROUNDS: u32 = 64;

// Kernel locks are released on process death. Never unlink the lock files:
// replacing their inodes would let two supervisors each hold a different lock.
fn lock_file(
    path: &std::path::Path,
    operation: rustix::fs::FlockOperation,
) -> Result<std::fs::File, String> {
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|e| format!("lock file: {e}"))?;
    rustix::fs::flock(&file, operation).map_err(|e| format!("state directory is busy: {e}"))?;
    Ok(file)
}

fn supervise_lock(state: &str) -> Result<(), String> {
    use rustix::fs::FlockOperation::{NonBlockingLockExclusive, Unlock};
    let root = std::path::Path::new(state);
    std::fs::create_dir_all(root).map_err(|e| e.to_string())?;
    // fd 1 is an inherited duplicate of the supervisor's open lock file.
    // flock belongs to that open-file description: the Node parent retains
    // ownership even if this helper is killed before it can report failure.
    rustix::fs::flock(rustix::stdio::stdout(), NonBlockingLockExclusive)
        .map_err(|e| format!("state directory is busy: {e}"))?;
    let heaps = root.join("heaps");
    std::fs::create_dir_all(&heaps).map_err(|e| e.to_string())?;
    // Old workers retain shared leases until they actually exit. Holding the
    // exclusive lease proves no abandoned incarnation can still be writing.
    let active_path = heaps.join("active.lock");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let active = loop {
        match lock_file(&active_path, NonBlockingLockExclusive) {
            Ok(file) => break file,
            Err(error) if std::time::Instant::now() >= deadline => return Err(error),
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(25)),
        }
    };
    // Cleanup is requested only AFTER the host validates persistent compatibility.
    eprintln!("{}", json!({"op":"locked", "incremental":true}));
    io::stderr().flush().map_err(|e| e.to_string())?;
    let mut input = io::stdin().lock();
    let mut command = String::new();
    input.read_line(&mut command).map_err(|e| e.to_string())?;
    if command.trim() != "prepare" {
        return Ok(());
    }
    let work = heaps.join("incarnations");
    if work.exists() {
        std::fs::remove_dir_all(&work).map_err(|e| e.to_string())?;
    }
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    rustix::fs::flock(&active, Unlock).map_err(|e| e.to_string())?;
    eprintln!("{{\"op\":\"ready\"}}");
    io::stderr().flush().map_err(|e| e.to_string())?;
    io::copy(&mut input, &mut io::sink()).map_err(|e| e.to_string())?;
    Ok(())
}

/// JSON computron budgets are decimal strings so JS never rounds a u64.
fn positive_integer(value: &Value, name: &str) -> Result<u64, String> {
    let amount = match value {
        Value::String(text) if !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()) => {
            text.parse::<u64>().ok()
        }
        Value::Number(number) => number.as_u64(),
        _ => None,
    };
    amount
        .filter(|n| *n > 0)
        .ok_or_else(|| format!("{name} must be a positive u64 integer"))
}

/// A request names the source to evaluate and may override the crank budget.
/// A malformed request is the client's mistake, not a VM halt: it is answered
/// with an error reply and the heap session stays open for the next request.
fn parse_request(request: &Value, crank_budget: u64) -> Result<(&str, u64), String> {
    let source = request["source"].as_str().ok_or("source required")?;
    let budget = if request["budget"].is_null() {
        crank_budget
    } else {
        positive_integer(&request["budget"], "budget")?
    };
    Ok((source, budget))
}

fn reply(stdout: &mut impl Write, message: Value) -> Result<(), String> {
    writeln!(stdout, "{message}").map_err(|e| e.to_string())?;
    stdout.flush().map_err(|e| e.to_string())
}

struct WorkerLimits {
    crank_budget: u64,
    bootstrap_budget: u64,
    slot_ceiling: u32,
    chunk_ceiling: u32,
    heap_mode: Mode,
}

impl WorkerLimits {
    fn parse(text: &str) -> Result<Self, String> {
        let value: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        Ok(Self {
            crank_budget: positive_integer(&value["crankBudget"], "crankBudget")?,
            bootstrap_budget: positive_integer(&value["bootstrapBudget"], "bootstrapBudget")?,
            slot_ceiling: u32::try_from(positive_integer(&value["slotCeiling"], "slotCeiling")?)
                .map_err(|_| "slotCeiling exceeds the u32 address space")?,
            chunk_ceiling: u32::try_from(positive_integer(&value["chunkCeiling"], "chunkCeiling")?)
                .map_err(|_| "chunkCeiling exceeds the u32 address space")?,
            heap_mode: match value.get("heapMode") {
                None => Mode::Standalone,
                Some(Value::String(mode)) if mode == "create" => Mode::Create,
                Some(Value::String(mode)) if mode == "resume" => Mode::Resume,
                _ => return Err("heapMode must be create or resume".into()),
            },
        })
    }

    fn apply(&self, machine: &mut Interp) -> Result<(), String> {
        machine
            .set_slot_ceiling(self.slot_ceiling)
            .map_err(|e| format!("slotCeiling refused: {e:?}"))?;
        machine
            .set_chunk_ceiling(self.chunk_ceiling as usize)
            .map_err(|e| format!("chunkCeiling refused: {e:?}"))?;
        Ok(())
    }
}

/// SQLite may ignore trailing bytes that do not make a full database page.
/// Check the fixed-size header of a self-contained heap. With a WAL, SQLite
/// must be allowed to recover an interrupted write to the main file.
fn check_heap_file(path: &str) -> Result<(), String> {
    let metadata = std::fs::metadata(path).map_err(|e| format!("stat heap: {e}"))?;
    if !metadata.is_file() || metadata.len() == 0 {
        return Err("published heap is not a nonempty regular file".into());
    }
    let wal_path = PathBuf::from(format!("{path}-wal"));
    match std::fs::metadata(&wal_path) {
        Ok(wal) if wal.len() > 0 => return Ok(()),
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("stat heap WAL: {e}")),
    }
    let mut file = File::open(path).map_err(|e| format!("open heap: {e}"))?;
    let mut header = [0; 18];
    file.read_exact(&mut header)
        .map_err(|e| format!("read heap header: {e}"))?;
    if &header[..16] != b"SQLite format 3\0" {
        return Err("published heap is not a SQLite database".into());
    }
    let page_size = match u16::from_be_bytes([header[16], header[17]]) {
        1 => 65536,
        size => u64::from(size),
    };
    if page_size < 512 || !page_size.is_power_of_two() || !metadata.len().is_multiple_of(page_size)
    {
        return Err("published heap has invalid SQLite page geometry".into());
    }
    Ok(())
}

// req: IH-RECOVERY-RESYNC-1
fn sync_heap_wal(
    wal: &Path,
    mut sync: impl FnMut(&Path) -> io::Result<()>,
) -> Result<(), StoreError> {
    let metadata = std::fs::symlink_metadata(wal)
        .map_err(|e| StoreError::Io(format!("stat heap WAL: {e}")))?;
    if !metadata.is_file() {
        return Err(StoreError::Io("heap WAL is not a regular file".into()));
    }
    if metadata.len() != 0 {
        sync(wal).map_err(|e| StoreError::Io(format!("sync recovered heap WAL: {e}")))?;
    }
    // The empty write transaction may just have created this name. A later
    // commit can be acknowledged only if recovery can find its WAL.
    let parent = wal
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    sync(parent).map_err(|e| StoreError::Io(format!("sync recovered heap directory: {e}")))
}

type SharedStore = Rc<RefCell<SqliteHeapStore>>;

fn close_store(store: SharedStore) -> Result<(), String> {
    Rc::try_unwrap(store)
        .map_err(|_| "close: heap store still in use".to_string())?
        .into_inner()
        .close()
        .map_err(|e| format!("close: {e:?}"))
}

/// Incremental mode creates only a fresh private incarnation or opens an
/// existing published heap. Standalone users can also resume older schemas.
fn open_heap(
    path: &str,
    signature: &Signature,
    limits: &WorkerLimits,
) -> Result<(SharedStore, StoreSession, bool), String> {
    open_heap_with_sync(path, signature, limits, |path| File::open(path)?.sync_all())
}

fn open_heap_with_sync(
    path: &str,
    signature: &Signature,
    limits: &WorkerLimits,
    mut sync: impl FnMut(&Path) -> io::Result<()>,
) -> Result<(SharedStore, StoreSession, bool), String> {
    let fresh = match limits.heap_mode {
        Mode::Standalone => !Path::new(path).exists(),
        Mode::Create => {
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
                .map_err(|e| format!("create heap: {e}"))?;
            true
        }
        Mode::Resume => {
            check_heap_file(path)?;
            false
        }
    };
    let store = match limits.heap_mode {
        Mode::Standalone | Mode::Create => SqliteHeapStore::open(path),
        Mode::Resume => {
            SqliteHeapStore::open_with_wal_fence(path, |wal| sync_heap_wal(wal, &mut sync))
        }
    }
    .map_err(|e| format!("open: {e:?}"))?;
    let store = Rc::new(RefCell::new(store));
    let mut session = if fresh {
        let mut machine = Interp::new();
        limits.apply(&mut machine)?;
        begin_store_session(machine, signature, &mut *store.borrow_mut())
            .map_err(|(_, e)| format!("begin: {e:?}"))?
    } else if limits.heap_mode == Mode::Resume {
        // req: IH-RECOVERY-WAKE-1
        resume_from_store_lazy(Rc::clone(&store), signature)
            .map_err(|e| format!("restore: {e:?}"))?
    } else {
        migrate_store(&mut *store.borrow_mut(), signature)
            .map_err(|e| format!("migrate: {e:?}"))?;
        resume_from_store(&*store.borrow(), signature).map_err(|e| format!("restore: {e:?}"))?
    };
    // Arena policy is not snapshot state. Reapply it after every restoration.
    limits.apply(session.machine_mut())?;
    Ok((store, session, fresh))
}

/// A checkpoint may only consume the successor announced to the host.
struct ReservedToken(Option<CommitToken>);

impl CommitTokenSource for ReservedToken {
    fn next_token(&mut self) -> Result<CommitToken, StoreError> {
        self.0
            .take()
            .ok_or(StoreError::TokenSource("reserved token already used"))
    }
}

fn checkpoint(
    session: &mut StoreSession,
    signature: &Signature,
    store: &mut SqliteHeapStore,
) -> Result<(), String> {
    checkpoint_to_store(session, signature, store).map_err(|e| format!("checkpoint: {e:?}"))?;
    Ok(())
}

fn reserve_token(current: CommitToken) -> Result<CommitToken, String> {
    mint_token(&mut RandomTokens, current).map_err(|e| format!("reserve checkpoint token: {e:?}"))
}

fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let path = args.next().ok_or(
        "usage: thixotrope-ironhorse-worker heap.sqlite profile lease limits-json [boot.js ...]",
    )?;
    if path == "--lock-state" {
        return supervise_lock(&args.next().ok_or("state directory required")?);
    }
    let profile = args.next().ok_or("runtime profile required")?;
    let active_path = args.next().ok_or("worker lease path required")?;
    let limits = WorkerLimits::parse(&args.next().ok_or("worker limits required")?)?;
    let _active = lock_file(
        std::path::Path::new(&active_path),
        rustix::fs::FlockOperation::LockShared,
    )?;
    let signature = Signature::new(&profile);
    let (store, mut session, fresh) = open_heap(&path, &signature, &limits)?;
    if fresh {
        for boot in args {
            let source = std::fs::read_to_string(&boot).map_err(|e| e.to_string())?;
            eval(&mut session, &source, limits.bootstrap_budget)
                .map_err(|e| format!("boot {boot}: {e}"))?;
        }
    }
    let mut next_token = reserve_token(session.token())?;
    if fresh {
        // req: IH-POLICY-BOOT-1
        match decide(limits.heap_mode, Event::Boot, &next_token.to_hex()) {
            Action::Continue => {}
            Action::Commit => {
                session.set_token_source(Box::new(ReservedToken(Some(next_token))));
                checkpoint_to_store(&mut session, &signature, &mut *store.borrow_mut())
                    .map_err(|e| format!("boot checkpoint: {e:?}"))?;
                next_token = reserve_token(session.token())?;
            }
            action => unreachable!("unexpected boot action: {action:?}"),
        }
    }
    let mut stdout = io::stdout().lock();
    let final_reply = serve_heap(
        io::stdin().lock(),
        &mut stdout,
        store,
        session,
        &signature,
        &limits,
        next_token,
    )?;
    if let Some(response) = final_reply {
        // SQLite's connection close can leave a WAL after a failed fold.
        // Do not acknowledge an image the supervisor cannot rename alone.
        if Path::new(&format!("{path}-wal"))
            .try_exists()
            .map_err(|e| format!("stat heap WAL: {e}"))?
        {
            return Err("closing the heap left a WAL sidecar".into());
        }
        reply(&mut stdout, response)?;
    }
    Ok(())
}

fn serve_heap(
    input: impl BufRead,
    mut stdout: impl Write,
    store: SharedStore,
    mut session: StoreSession,
    signature: &Signature,
    limits: &WorkerLimits,
    mut next_token: CommitToken,
) -> Result<Option<Value>, String> {
    reply(
        &mut stdout,
        json!({
            "op":"ready",
            "token":session.token().to_hex(),
            "nextToken":next_token.to_hex(),
            "features":["deliver-v1"]
        }),
    )?;
    let mut final_reply = None;
    let mut lines = input.lines();
    loop {
        let Some(line) = lines.next() else {
            // req: IH-POLICY-STOP-1
            match decide(limits.heap_mode, Event::Disconnect, &next_token.to_hex()) {
                Action::Stop => break,
                action => unreachable!("unexpected disconnect action: {action:?}"),
            }
        };
        let line = line.map_err(|e| e.to_string())?;
        let request: Value = match serde_json::from_str(&line) {
            Ok(request) => request,
            Err(error) => {
                reply(
                    &mut stdout,
                    json!({"op":"error", "message":error.to_string()}),
                )?;
                continue;
            }
        };
        if request["op"] == "close" {
            // req: IH-POLICY-STOP-1
            match decide(limits.heap_mode, Event::Close, &next_token.to_hex()) {
                Action::CommitAndStop => {
                    session.set_token_source(Box::new(RandomTokens));
                    checkpoint(&mut session, signature, &mut store.borrow_mut())?;
                }
                Action::Stop => {}
                action => unreachable!("unexpected close action: {action:?}"),
            }
            break;
        }
        if request["op"] == "checkpoint" {
            let event = Event::Checkpoint {
                close: request["close"].as_bool(),
                token: request["token"].as_str(),
            };
            // req: IH-POLICY-REQUEST-1
            let close = match decide(limits.heap_mode, event, &next_token.to_hex()) {
                Action::Commit => false,
                Action::CommitAndStop => true,
                Action::InvalidClose => {
                    reply(
                        &mut stdout,
                        json!({"op":"error", "message":"checkpoint close must be a boolean"}),
                    )?;
                    continue;
                }
                Action::InvalidToken => {
                    reply(
                        &mut stdout,
                        json!({"op":"error", "message":"checkpoint token does not match the reserved token"}),
                    )?;
                    continue;
                }
                action => unreachable!("unexpected checkpoint action: {action:?}"),
            };

            session.set_token_source(Box::new(ReservedToken(Some(next_token))));
            checkpoint(&mut session, signature, &mut store.borrow_mut())?;
            next_token = reserve_token(session.token())?;
            let response = json!({
                "op":"result",
                "token":session.token().to_hex(),
                "nextToken":next_token.to_hex()
            });
            if close {
                final_reply = Some(response);
                break;
            }
            reply(&mut stdout, response)?;
            continue;
        }
        let (source, budget) = match parse_request(&request, limits.crank_budget) {
            Ok(parsed) => parsed,
            Err(error) => {
                reply(&mut stdout, json!({"op":"error", "message":error}))?;
                continue;
            }
        };
        let delivery = request["op"] == "deliver";
        let extraction_budget = if delivery && !request["drainBudget"].is_null() {
            match positive_integer(&request["drainBudget"], "drainBudget") {
                Ok(budget) => budget,
                Err(error) => {
                    reply(&mut stdout, json!({"op":"error", "message":error}))?;
                    continue;
                }
            }
        } else {
            limits.crank_budget
        };
        let outcome = if delivery {
            deliver(&mut session, source, budget, extraction_budget)
        } else {
            eval(&mut session, source, budget)
        };
        let result = match outcome {
            Ok(result) => result,
            Err(error) => {
                reply(&mut stdout, json!({"op":"fatal", "message":error}))?;
                return Err(error);
            }
        };
        // Results leave the live heap speculative until the host checkpoints.
        reply(&mut stdout, json!({"op":"result", "result":result}))?;
    }
    // Disconnect and ordinary incremental close discard speculative state.
    drop(session);
    close_store(store)?;
    Ok(final_reply)
}

fn main() {
    let result = std::thread::Builder::new()
        .stack_size(ironhorse_vm::NATIVE_STACK_BYTES)
        .spawn(run)
        .expect("worker thread")
        .join();
    match result {
        Ok(Ok(())) => {}
        // req: IH-RECOVERY-FAULT-1
        Err(payload) if payload.is::<StoreFault>() => {
            let fault = payload.downcast::<StoreFault>().unwrap();
            eprintln!("worker storage failure: {:?}", fault.0);
            std::process::exit(1);
        }
        other => {
            if std::env::args().nth(1).as_deref() == Some("--lock-state") {
                eprintln!(
                    "{}",
                    json!({"op": "error", "message": format!("{other:?}")})
                );
            } else {
                eprintln!("worker failed: {other:?}");
            }
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ironhorse_snapshot::store::MemoryStore;

    fn test_limits() -> WorkerLimits {
        WorkerLimits::parse(r#"{"crankBudget":"100000000","bootstrapBudget":"1000000000","slotCeiling":2000000,"chunkCeiling":536870912}"#).unwrap()
    }

    /// A directory removed when the guard drops.
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn temp_heap_dir(label: &str) -> (std::path::PathBuf, Cleanup) {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "thixotrope-worker-{label}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        (dir.clone(), Cleanup(dir))
    }

    #[test]
    fn empty_wal_syncs_directory_before_ready() {
        let (dir, _cleanup) = temp_heap_dir("empty-wal-sync");
        let dir = dir.canonicalize().unwrap();
        let heap = dir.join("heap.sqlite");
        let path = heap.to_str().unwrap();
        let wal = dir.join("heap.sqlite-wal");
        let signature = Signature::new("empty-wal-sync");
        let mut limits = test_limits();
        limits.heap_mode = Mode::Create;
        let (store, session, _) = open_heap(path, &signature, &limits).unwrap();
        drop(session);
        close_store(store).unwrap();

        limits.heap_mode = Mode::Resume;
        let mut calls = Vec::new();
        for empty_sidecar in [false, true] {
            assert!(!wal.exists());
            if empty_sidecar {
                std::fs::write(&wal, []).unwrap();
            }
            for fail in [true, false] {
                calls.clear();
                let result = open_heap_with_sync(path, &signature, &limits, |target| {
                    assert_eq!(wal.metadata()?.len(), 0);
                    calls.push(target.to_path_buf());
                    if fail {
                        Err(io::Error::other("injected directory sync failure"))
                    } else {
                        Ok(())
                    }
                });
                assert_eq!(calls, [dir.clone()]);
                if fail {
                    let Err(error) = result else {
                        panic!("empty WAL reached readiness without a durable name");
                    };
                    assert!(error.contains("sync recovered heap directory:"), "{error}");
                } else {
                    let (store, session, _) = result.unwrap();
                    drop(session);
                    close_store(store).unwrap();
                }
            }
        }
    }

    #[test]
    fn recovered_wal_sync_failure_preserves_main_and_wal() {
        let (dir, _cleanup) = temp_heap_dir("recovered-wal-sync");
        let dir = dir.canonicalize().unwrap();
        let source = dir.join("source.sqlite");
        let signature = Signature::new("recovered-wal-sync");
        let mut limits = test_limits();
        let (store, session, _) = open_heap(source.to_str().unwrap(), &signature, &limits).unwrap();
        let predecessor = session.token();
        drop(session);
        close_store(store).unwrap();
        let main_bytes = std::fs::read(&source).unwrap();

        limits.heap_mode = Mode::Resume;
        let (writer, mut session, _) =
            open_heap(source.to_str().unwrap(), &signature, &limits).unwrap();
        eval(&mut session, "var marker = 47;", limits.crank_budget).unwrap();
        checkpoint(&mut session, &signature, &mut writer.borrow_mut()).unwrap();
        let successor = session.token();
        assert_ne!(predecessor, successor);
        let wal_bytes = std::fs::read(dir.join("source.sqlite-wal")).unwrap();
        assert!(!wal_bytes.is_empty());
        drop(session);
        close_store(writer).unwrap();

        let heap = dir.join("heap.sqlite");
        let wal = dir.join("heap.sqlite-wal");
        std::fs::write(&heap, &main_bytes).unwrap();
        std::fs::write(&wal, &wal_bytes).unwrap();
        for (failure, expected, operation) in [
            (Some(&wal), vec![wal.clone()], "sync recovered heap WAL:"),
            (
                Some(&dir),
                vec![wal.clone(), dir.clone()],
                "sync recovered heap directory:",
            ),
            (None, vec![wal.clone(), dir.clone()], ""),
        ] {
            let mut calls = Vec::new();
            let result = open_heap_with_sync(heap.to_str().unwrap(), &signature, &limits, |path| {
                calls.push(path.to_path_buf());
                if failure.is_some_and(|target| target == path) {
                    return Err(io::Error::other("injected sync failure"));
                }
                Ok(())
            });
            assert_eq!(calls, expected);
            if failure.is_some() {
                let Err(error) = result else {
                    panic!("resume passed a failed sync");
                };
                assert!(error.contains(operation), "{error}");
                // SQLite has dropped the failed connection. Retry from these
                // exact files; a close-time fold would lose this property.
                assert_eq!(std::fs::read(&heap).unwrap(), main_bytes);
                assert_eq!(std::fs::read(&wal).unwrap(), wal_bytes);
            } else {
                let (store, mut recovered, _) = result.unwrap();
                assert_eq!(recovered.token(), successor);
                assert_eq!(
                    eval(&mut recovered, "marker", limits.crank_budget).unwrap(),
                    "47"
                );
                drop(recovered);
                close_store(store).unwrap();
                assert!(!wal.exists());
            }
        }
    }

    #[test]
    fn supervised_wake_faults_only_sparse_buffer_extents() {
        let (dir, _cleanup) = temp_heap_dir("sparse-wake");
        let heap = dir.join("heap.sqlite");
        let path = heap.to_str().unwrap();
        let mut limits = test_limits();
        let signature = Signature::new("sparse-wake");
        limits.heap_mode = Mode::Create;
        let (store, mut session, fresh) = open_heap(path, &signature, &limits).unwrap();
        assert!(fresh);
        let bootstrap = "globalThis.bytes = new Uint8Array(16 * 1024 * 1024);\
            bytes[0] = 11; bytes[8388608] = 22; bytes[16777215] = 33;\
            globalThis.thixotropeTakeOutbound = () => [bytes.length, bytes[0], bytes[8388608], bytes[16777215]]; 0";
        eval(&mut session, bootstrap, limits.bootstrap_budget).unwrap();
        checkpoint(&mut session, &signature, &mut store.borrow_mut()).unwrap();
        let predecessor = session.token();
        drop(session);
        close_store(store).unwrap();

        limits.heap_mode = Mode::Resume;
        let (store, mut session, fresh) = open_heap(path, &signature, &limits).unwrap();
        assert!(!fresh);
        assert_eq!(session.token(), predecessor);
        let bounded = |session: &mut StoreSession| {
            // This buffer alone spans 256 extents. Allow room for runtime metadata.
            let count = session.machine_mut().chunks().resident_extent_count();
            assert!(count <= 16, "resident extents: {count}");
        };
        bounded(&mut session);
        let budget = limits.crank_budget;
        assert_eq!(
            deliver(&mut session, "bytes[8388608] += 5", budget, budget).unwrap(),
            "[16777216,11,27,33]"
        );
        bounded(&mut session);
        checkpoint(&mut session, &signature, &mut store.borrow_mut()).unwrap();
        let successor = session.token();
        assert_ne!(successor, predecessor);
        drop(session);
        close_store(store).unwrap();

        let (store, mut session, _) = open_heap(path, &signature, &limits).unwrap();
        assert_eq!(session.token(), successor);
        bounded(&mut session);
        assert_eq!(
            deliver(&mut session, "0", budget, budget).unwrap(),
            "[16777216,11,27,33]"
        );
        bounded(&mut session);
        drop(session);
        close_store(store).unwrap();
    }

    #[test]
    fn configured_heap_above_default_survives_restore() {
        let limits = test_limits();
        let signature = Signature::new("configured-heap");
        let mut store = MemoryStore::new();
        let mut machine = Interp::new();
        limits.apply(&mut machine).unwrap();
        let mut session = begin_store_session(machine, &signature, &mut store)
            .map_err(|(_, error)| error)
            .unwrap();
        assert_eq!(
            eval(
                &mut session,
                "globalThis.kept = null; for (var i = 0; i < 350000; i++) kept = {n:i, next:kept}; kept.n",
                limits.crank_budget
            )
            .unwrap(),
            "349999"
        );
        assert!(
            session.machine_mut().slots().capacity() > ironhorse_vm::value::DEFAULT_SLOT_CEILING
        );
        checkpoint_to_store(&mut session, &signature, &mut store).unwrap();
        drop(session);
        let mut restored = resume_from_store(&store, &signature).unwrap();
        limits.apply(restored.machine_mut()).unwrap();
        assert_eq!(
            restored.machine_mut().slots().ceiling(),
            limits.slot_ceiling
        );
        assert_eq!(
            restored.machine_mut().chunks().ceiling(),
            limits.chunk_ceiling as usize
        );
        assert_eq!(
            eval(&mut restored, "kept.n", limits.crank_budget).unwrap(),
            "349999"
        );
    }

    #[test]
    fn configured_heap_and_meter_failures_remain_distinct() {
        for heap_failure in [false, true] {
            let signature = Signature::new("configured-refusal");
            let mut store = MemoryStore::new();
            let mut session = begin_store_session(Interp::new(), &signature, &mut store)
                .map_err(|(_, error)| error)
                .unwrap();
            // Link builtins before restricting subsequent guest allocation.
            eval(&mut session, "globalThis.kept = []", 1000000).unwrap();
            let budget = if heap_failure {
                let ceiling = session.machine_mut().slots().capacity() + 100;
                session.machine_mut().set_slot_ceiling(ceiling).unwrap();
                10000000
            } else {
                1000
            };
            let error = eval(
                &mut session,
                "for (var i = 0; i < 10000; i++) kept.push({i}); kept.length",
                budget,
            )
            .unwrap_err();
            assert!(
                error.contains(if heap_failure {
                    "HeapExhausted"
                } else {
                    "MeterAbort"
                }),
                "{error}"
            );
        }
    }

    #[test]
    fn worker_limits_preserve_u64_budgets_and_validate_ceilings() {
        let limits = WorkerLimits::parse(r#"{"crankBudget":"9007199254740993","bootstrapBudget":"18446744073709551615","slotCeiling":2000000,"chunkCeiling":536870912}"#).unwrap();
        assert_eq!(limits.crank_budget, 9_007_199_254_740_993);
        assert_eq!(limits.bootstrap_budget, u64::MAX);
        assert!(positive_integer(&json!(0), "budget").is_err());
        assert!(positive_integer(&json!("18446744073709551616"), "budget").is_err());
    }

    #[test]
    fn configured_ceilings_above_consensus_limits_are_refused() {
        let mut limits = test_limits();
        limits.slot_ceiling = ironhorse_vm::CONSENSUS_MAX_SLOT_CEILING + 1;
        assert!(limits
            .apply(&mut Interp::new())
            .unwrap_err()
            .contains("slotCeiling refused"));
        limits.slot_ceiling = test_limits().slot_ceiling;
        limits.chunk_ceiling = (ironhorse_vm::CONSENSUS_MAX_CHUNK_CEILING + 1) as u32;
        assert!(limits
            .apply(&mut Interp::new())
            .unwrap_err()
            .contains("chunkCeiling refused"));
    }

    #[test]
    fn malformed_requests_are_answered_rather_than_fatal() {
        let crank_budget = 42;
        assert_eq!(
            parse_request(&json!({"op":"eval","source":"1"}), crank_budget).unwrap(),
            ("1", crank_budget)
        );
        assert_eq!(
            parse_request(
                &json!({"op":"eval","source":"1","budget":"9007199254740993"}),
                crank_budget
            )
            .unwrap(),
            ("1", 9_007_199_254_740_993)
        );
        assert_eq!(
            parse_request(&json!({"op":"eval"}), crank_budget).unwrap_err(),
            "source required"
        );
        assert_eq!(
            parse_request(&json!({"op":"eval","source":"1","budget":0}), crank_budget).unwrap_err(),
            "budget must be a positive u64 integer"
        );
        let mut out = Vec::new();
        let error = json!({"op":"error", "message":"budget must be a positive u64 integer"});
        reply(&mut out, error.clone()).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.ends_with('\n') && !text.trim_end().contains('\n'));
        assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), error);
    }

    #[test]
    fn worker_compilation_is_charged_without_changing_script_semantics() {
        let source = "var n = 7; n";
        let signature = Signature::new("worker-compile-test");
        let mut store = MemoryStore::new();
        let mut session = begin_store_session(Interp::new(), &signature, &mut store)
            .map_err(|(_, error)| error)
            .unwrap();
        let meter = ironhorse_compile::ParseMeter::with_budget(u64::MAX);
        let (code, symbols) = ironhorse_compile::compile_atoms_goal_with_meter(
            source,
            ironhorse_compile::Goal::Script,
            false,
            meter.clone(),
        )
        .unwrap();
        let mut baseline = Interp::new();
        baseline.link_intrinsics(&parse_symbols(&symbols));
        let expected = baseline.run(&code);
        assert_eq!(
            eval(&mut session, source, 1_000_000).unwrap(),
            expected.result
        );
        assert_eq!(
            session.machine_mut().meter_index(),
            expected.meter_raw + meter.raw()
        );
    }

    /// Every incomplete crank is fatal, so none is committed; a host
    /// allocation failure says so, and is never reported as a guest halt.
    #[test]
    fn a_host_allocation_failure_is_fatal_and_named_as_the_hosts() {
        use ironhorse_vm::Halt;
        let host = crank_halted(&Halt::HostAllocationFailed);
        assert!(
            host.starts_with("host failure, crank not committed"),
            "{host}"
        );
        assert!(!host.contains("guest crank halted"), "{host}");
        assert_eq!(
            crank_halted(&Halt::HeapExhausted),
            "guest crank halted: HeapExhausted"
        );
    }

    #[test]
    fn worker_admission_refuses_before_link_or_dispatch() {
        let signature = Signature::new("worker-compile-test");
        let mut store = MemoryStore::new();
        let mut session = begin_store_session(Interp::new(), &signature, &mut store)
            .map_err(|(_, error)| error)
            .unwrap();
        let start = session.machine_mut().meter_index();
        let source = format!("/*{}*/ 1", "x".repeat(1_000_000));
        assert_eq!(
            eval(&mut session, &source, 32).unwrap_err(),
            "guest crank halted: MeterAbort during compilation"
        );
        assert_eq!(session.machine_mut().meter_index() - start, 32 << 16);
        assert!(session.machine_mut().program_symbol_names().is_empty());
    }

    /// A heap at an older store schema is upgraded in place before it
    /// resumes. The heap is written by this build and restamped as schema
    /// 35, the last schema before the commit token, whose small state is
    /// laid out as the current one.
    #[test]
    fn an_older_schema_heap_is_migrated_before_it_resumes() {
        use ironhorse_snapshot::store::{HeapStore, StoreManifest, STORE_SCHEMA_VERSION};
        let (dir, _cleanup) = temp_heap_dir("migrate");
        let path = dir.join("heap.sqlite");
        let path = path.to_str().unwrap();
        let signature = Signature::new("worker-migration-test");

        let (store, mut session, fresh) = open_heap(path, &signature, &test_limits()).unwrap();
        assert!(fresh);
        assert_eq!(eval(&mut session, "var n = 7; n", 1_000_000).unwrap(), "7");
        checkpoint_to_store(&mut session, &signature, &mut *store.borrow_mut()).unwrap();
        drop(session);
        let current = store.borrow().manifest().unwrap();
        let older = StoreManifest {
            store_schema: 35,
            ..current.clone()
        };
        // Schema 35 framed the 32 sections of its day: the restamped state
        // is framed as that schema framed it.
        let small = ironhorse_snapshot::store_sections::small_state_at_schema(
            &store.borrow().read_small_state().unwrap(),
            older.store_schema,
        )
        .unwrap();
        store
            .borrow_mut()
            .replace_for_migration(&current, &older, &small)
            .unwrap();
        close_store(store).unwrap();

        let (store, mut session, fresh) = open_heap(path, &signature, &test_limits()).unwrap();
        assert!(!fresh);
        assert_eq!(
            store.borrow().manifest().unwrap(),
            StoreManifest {
                store_schema: STORE_SCHEMA_VERSION,
                ..current
            }
        );
        assert_eq!(eval(&mut session, "var n; n + 1", 1_000_000).unwrap(), "8");
    }

    #[test]
    fn cranks_are_committed_at_close_and_not_before() {
        use ironhorse_snapshot::store::HeapStore;
        let (dir, _cleanup) = temp_heap_dir("close");
        let path = dir.join("heap.sqlite");
        let path = path.to_str().unwrap();
        let signature = Signature::new("worker-close-test");
        let limits = test_limits();

        // As `run` does: boot, then the one checkpoint before the serving loop.
        let (store, mut session, fresh) = open_heap(path, &signature, &limits).unwrap();
        assert!(fresh);
        assert_eq!(
            eval(&mut session, "var n = 0; n", limits.bootstrap_budget).unwrap(),
            "0"
        );
        checkpoint_to_store(&mut session, &signature, &mut *store.borrow_mut()).unwrap();
        let booted = store.borrow().manifest().unwrap().epoch;
        for expected in ["1", "2", "3"] {
            assert_eq!(
                eval(&mut session, "var n; n = n + 1; n", limits.crank_budget).unwrap(),
                expected
            );
        }
        // A crank commits nothing by itself: the file still holds only the boot.
        assert_eq!(store.borrow().manifest().unwrap().epoch, booted);
        let next_token = reserve_token(session.token()).unwrap();
        assert!(serve_heap(
            &b"{\"op\":\"close\"}\n"[..],
            io::sink(),
            store,
            session,
            &signature,
            &limits,
            next_token,
        )
        .unwrap()
        .is_none());

        let (store, mut session, fresh) = open_heap(path, &signature, &limits).unwrap();
        assert!(!fresh);
        assert!(
            store.borrow().manifest().unwrap().epoch > booted,
            "close committed"
        );
        assert_eq!(
            eval(&mut session, "var n; n", limits.crank_budget).unwrap(),
            "3"
        );
    }

    #[test]
    fn finalizers_run_within_the_delivery_that_frees_their_targets() {
        let signature = Signature::new("worker-finalization");
        let mut store = MemoryStore::new();
        let mut session = begin_store_session(Interp::new(), &signature, &mut store)
            .map_err(|(_, error)| error)
            .unwrap();
        let budget = test_limits().crank_budget;
        eval(
            &mut session,
            "globalThis.gone = []; \
             globalThis.registry = new FinalizationRegistry(held => gone.push(held)); \
             globalThis.target = {}; registry.register(target, 'a'); 0",
            budget,
        )
        .unwrap();
        // The target dies in this crank. Its callback has not run when the
        // script reads `gone`, and has run by the time the crank is answered.
        assert_eq!(
            eval(&mut session, "target = null; gone.length", budget).unwrap(),
            "0"
        );
        assert!(!session.machine_mut().finalization_cleanup_pending());
        assert_eq!(
            eval(&mut session, "JSON.stringify(gone)", budget).unwrap(),
            "[\"a\"]"
        );
    }

    #[test]
    fn a_cleanup_cascade_is_followed_to_its_end_and_an_endless_one_is_halted() {
        let signature = Signature::new("worker-finalization-cascade");
        let mut store = MemoryStore::new();
        let mut session = begin_store_session(Interp::new(), &signature, &mut store)
            .map_err(|(_, error)| error)
            .unwrap();
        let budget = test_limits().crank_budget;
        // Each callback registers one more doomed target, five times over:
        // every round's garbage flags the next, and the rounds end.
        eval(
            &mut session,
            "globalThis.rounds = 0; \
             globalThis.registry = new FinalizationRegistry(() => { \
               rounds += 1; if (rounds < 6) registry.register({}, 0); \
             }); \
             registry.register({}, 0); 0",
            budget,
        )
        .unwrap();
        assert_eq!(eval(&mut session, "rounds", budget).unwrap(), "6");
        // A cascade without an end is halted: by the round count when its
        // callbacks are cheap, by the budget the rounds share when they are
        // not. The cascade begins in the crank that registers it.
        let cheap = eval(
            &mut session,
            "globalThis.endless = new FinalizationRegistry(() => endless.register({}, 0)); \
             endless.register({}, 0); 0",
            budget,
        )
        .unwrap_err();
        assert!(cheap.contains("finalization cascade exceeded"), "{cheap}");
    }

    #[test]
    fn a_costly_cleanup_cascade_spends_the_rounds_shared_budget() {
        let signature = Signature::new("worker-finalization-budget");
        let mut store = MemoryStore::new();
        let mut session = begin_store_session(Interp::new(), &signature, &mut store)
            .map_err(|(_, error)| error)
            .unwrap();
        // Each round burns well over the small budget's share of 64 rounds,
        // so the meter halts the cascade before the round count does.
        let costly = eval(
            &mut session,
            "globalThis.costly = new FinalizationRegistry(() => { \
               let x = 0; for (let i = 0; i < 100000; i += 1) x += i; \
               costly.register({}, x); \
             }); \
             costly.register({}, 0); 0",
            200_000,
        )
        .unwrap_err();
        assert!(
            costly.contains("guest crank halted") && !costly.contains("cascade exceeded"),
            "{costly}"
        );
    }

    fn delivery_session() -> (StoreSession, MemoryStore) {
        let signature = Signature::new("combined-delivery");
        let mut store = MemoryStore::new();
        let session = begin_store_session(Interp::new(), &signature, &mut store)
            .map_err(|(_, error)| error)
            .unwrap();
        (session, store)
    }

    const TEST_OUTBOX: &str = "globalThis.frames = []; \
        globalThis.thixotropeTakeOutbound = () => { \
          const result = frames; frames = []; return result; \
        }; 0";

    #[test]
    fn combined_delivery_includes_jobs_and_finalizer_frames_before_extracting() {
        let (mut session, _) = delivery_session();
        let budget = test_limits().crank_budget;
        eval(&mut session, TEST_OUTBOX, budget).unwrap();
        eval(
            &mut session,
            "globalThis.registry = new FinalizationRegistry(held => { \
            frames.push('final:' + held); \
            Promise.resolve().then(() => frames.push('cleanup-job')); \
          }); \
          globalThis.dispatch = () => { \
            frames.push('sync'); \
            Promise.resolve().then(() => { \
              frames.push('job'); registry.register({}, 'gone'); \
            }); \
          }; 0",
            budget,
        )
        .unwrap();
        let frames = deliver(&mut session, "dispatch()", budget, budget).unwrap();
        assert_eq!(frames, r#"["sync","job","final:gone","cleanup-job"]"#);
        assert!(!session.machine_mut().finalization_cleanup_pending());
        assert_eq!(
            eval(&mut session, "JSON.stringify(frames)", budget).unwrap(),
            "[]"
        );
    }

    #[test]
    fn combined_delivery_completes_cleanup_cascades_and_survives_restore() {
        let (mut session, mut store) = delivery_session();
        let budget = test_limits().crank_budget;
        eval(&mut session, TEST_OUTBOX, budget).unwrap();
        eval(
            &mut session,
            "globalThis.rounds = 0; \
            globalThis.registry = new FinalizationRegistry(() => { \
              rounds += 1; frames.push(rounds); \
              if (rounds < 6) registry.register({}, 0); \
            }); 0",
            budget,
        )
        .unwrap();
        assert_eq!(
            deliver(&mut session, "registry.register({}, 0)", budget, budget).unwrap(),
            "[1,2,3,4,5,6]"
        );
        assert!(!session.machine_mut().finalization_cleanup_pending());
        let signature = Signature::new("combined-delivery");
        checkpoint_to_store(&mut session, &signature, &mut store).unwrap();
        let mut restored = resume_from_store(&store, &signature).unwrap();
        assert_eq!(
            deliver(&mut restored, "frames.push(++rounds)", budget, budget).unwrap(),
            "[7]"
        );
    }

    #[test]
    fn combined_delivery_halts_on_an_endless_cleanup_before_extracting() {
        let (mut session, _) = delivery_session();
        let budget = test_limits().crank_budget;
        eval(&mut session, TEST_OUTBOX, budget).unwrap();
        let error = deliver(
            &mut session,
            "globalThis.endless = new FinalizationRegistry(() => endless.register({}, 0)); \
             endless.register({}, 0); 0",
            budget,
            budget,
        )
        .unwrap_err();
        assert!(error.contains("finalization cascade exceeded"), "{error}");
    }

    #[test]
    fn combined_delivery_keeps_extraction_budget_separate() {
        let (mut session, _) = delivery_session();
        let budget = test_limits().crank_budget;
        eval(&mut session, TEST_OUTBOX, budget).unwrap();
        let error = deliver(&mut session, "frames.push('ready')", budget, 1).unwrap_err();
        assert!(error.contains("MeterAbort"), "{error}");
    }
}
