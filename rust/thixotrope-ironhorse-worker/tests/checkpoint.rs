use serde_json::{json, Value};
use std::{
    fs::{self, OpenOptions},
    io::{BufRead, BufReader, Lines, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdout, Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

struct TempHeap(PathBuf);

impl TempHeap {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "thixotrope-checkpoint-{label}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> PathBuf {
        self.0.join("heap.sqlite")
    }

    fn start(&self, mode: &str) -> Worker {
        self.start_with_boot(mode, None)
    }

    fn start_with_boot(&self, mode: &str, boot: Option<&Path>) -> Worker {
        let limits = json!({
            "crankBudget": "100000000",
            "bootstrapBudget": "1000000000",
            "slotCeiling": 2000000,
            "chunkCeiling": 536870912,
            "heapMode": mode
        });
        let mut child = Command::new(env!("CARGO_BIN_EXE_thixotrope-ironhorse-worker"))
            .arg(self.path())
            .arg("checkpoint-test")
            .arg(self.0.join("active.lock"))
            .arg(limits.to_string())
            .args(boot)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let replies = Some(BufReader::new(child.stdout.take().unwrap()).lines());
        Worker { child, replies }
    }
}

impl Drop for TempHeap {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Worker {
    child: Child,
    replies: Option<Lines<BufReader<ChildStdout>>>,
}

impl Worker {
    fn receive(&mut self) -> Value {
        let line = self.replies.as_mut().unwrap().next().unwrap().unwrap();
        serde_json::from_str(&line).unwrap()
    }

    fn ready(&mut self) -> Value {
        let ready = self.receive();
        assert_eq!(ready["op"], "ready");
        assert_eq!(ready["features"], json!(["deliver-v1"]));
        assert_ne!(token(&ready, "token"), token(&ready, "nextToken"));
        ready
    }

    fn send(&mut self, request: Value) {
        let stdin = self.child.stdin.as_mut().unwrap();
        writeln!(stdin, "{request}").unwrap();
    }

    fn eval(&mut self, source: &str, expected: &str) {
        self.send(json!({"op": "eval", "source": source}));
        assert_eq!(self.receive(), json!({"op": "result", "result": expected}));
    }

    fn checkpoint(&mut self, reserved: &str, close: bool) -> Value {
        self.send(json!({"op": "checkpoint", "token": reserved, "close": close}));
        let response = self.receive();
        assert_eq!(response["op"], "result");
        assert_eq!(token(&response, "token"), reserved);
        assert_ne!(token(&response, "nextToken"), reserved);
        response
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn token<'a>(message: &'a Value, field: &str) -> &'a str {
    let token = message[field].as_str().unwrap();
    assert_eq!(token.len(), 32, "invalid token {token}");
    assert!(token
        .bytes()
        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)));
    assert!(token.bytes().any(|byte| byte != b'0'));
    token
}

#[test]
fn supervised_bootstrap_is_durable_only_after_an_explicit_checkpoint() {
    let abandoned = TempHeap::new("abandoned-bootstrap");
    let boot = abandoned.0.join("boot.js");
    fs::write(
        &boot,
        "globalThis.bootCount = (globalThis.bootCount ?? 0) + 1;",
    )
    .unwrap();
    let mut worker = abandoned.start_with_boot("create", Some(&boot));
    let ready = worker.ready();
    worker.eval("bootCount", "1");
    drop(worker.child.stdin.take());
    assert!(worker.child.wait().unwrap().success());

    let mut uncheckpointed = abandoned.start("resume");
    assert_eq!(uncheckpointed.ready()["token"], ready["token"]);
    uncheckpointed.eval("typeof bootCount === 'undefined'", "true");
    drop(uncheckpointed.child.stdin.take());
    assert!(uncheckpointed.child.wait().unwrap().success());

    let published = TempHeap::new("published-bootstrap");
    let mut worker = published.start_with_boot("create", Some(&boot));
    let ready = worker.ready();
    let committed = token(&ready, "nextToken");
    worker.checkpoint(committed, true);
    assert!(worker.child.wait().unwrap().success());

    let mut resumed = published.start_with_boot("resume", Some(&boot));
    assert_eq!(resumed.ready()["token"], committed);
    resumed.eval("bootCount", "1");
    drop(resumed.child.stdin.take());
    assert!(resumed.child.wait().unwrap().success());
}

#[test]
fn reserved_token_selects_the_durable_heap_after_process_failure() {
    let heap = TempHeap::new("recovery");
    let mut first = heap.start("create");
    let ready = first.ready();
    first.eval("globalThis.count = 0; count", "0");
    first.send(json!({"op": "checkpoint", "token": ready["token"], "close": true}));
    assert_eq!(first.receive()["op"], "error");
    let initial = token(&ready, "nextToken");
    first.checkpoint(initial, true);
    assert!(first.child.wait().unwrap().success());
    assert!(!heap.path().with_extension("sqlite-wal").exists());
    assert!(!heap.path().with_extension("sqlite-shm").exists());

    let mut before_commit = heap.start("resume");
    assert_eq!(before_commit.ready()["token"], initial);
    before_commit.eval("count = count + 1; count", "1");
    before_commit.child.kill().unwrap();
    assert!(!before_commit.child.wait().unwrap().success());

    let mut after_commit = heap.start("resume");
    let ready = after_commit.ready();
    assert_eq!(ready["token"], initial);
    after_commit.eval("count", "0");
    after_commit.eval("count = count + 1; count", "1");
    let reserved = token(&ready, "nextToken");
    // Force the reply to fail after SQLite has committed the reserved token.
    drop(after_commit.replies.take());
    after_commit.send(json!({"op": "checkpoint", "token": reserved, "close": false}));
    assert!(!after_commit.child.wait().unwrap().success());

    let mut recovered = heap.start("resume");
    let ready = recovered.ready();
    assert_eq!(ready["token"], reserved);
    recovered.eval("count", "1");
    recovered.eval("count = count + 1; count", "2");
    let committed = token(&ready, "nextToken");
    recovered.checkpoint(committed, false);
    recovered.eval("count = count + 1; count", "3");
    // Leave the WAL behind, as a killed supervisor and worker can.
    recovered.child.kill().unwrap();
    assert!(!recovered.child.wait().unwrap().success());
    assert!(heap.path().with_extension("sqlite-wal").exists());
    // An interrupted WAL fold may have left a partial extension to the
    // main file. With the WAL present, let SQLite recover that commit.
    OpenOptions::new()
        .append(true)
        .open(heap.path())
        .unwrap()
        .write_all(&[0; 97])
        .unwrap();

    let mut closed = heap.start("resume");
    assert_eq!(closed.ready()["token"], committed);
    closed.eval("count", "2");
    closed.eval("count = count + 1; count", "3");
    closed.send(json!({"op": "close"}));
    assert!(closed.child.wait().unwrap().success());

    let mut disconnected = heap.start("resume");
    assert_eq!(disconnected.ready()["token"], committed);
    disconnected.eval("count", "2");
    disconnected.eval("count = count + 1; count", "3");
    drop(disconnected.child.stdin.take());
    assert!(disconnected.child.wait().unwrap().success());

    let mut halted = heap.start("resume");
    assert_eq!(halted.ready()["token"], committed);
    halted.eval("count", "2");
    halted.send(json!({"op": "eval", "source": "count = 3; while (true) {}", "budget": 1000}));
    assert_eq!(halted.receive()["op"], "fatal");
    assert!(!halted.child.wait().unwrap().success());

    let mut final_worker = heap.start("resume");
    assert_eq!(final_worker.ready()["token"], committed);
    final_worker.eval("count", "2");
    drop(final_worker.child.stdin.take());
    assert!(final_worker.child.wait().unwrap().success());
}

#[test]
fn incremental_heap_modes_refuse_missing_existing_or_damaged_files() {
    let heap = TempHeap::new("open");
    let path = heap.path();
    assert!(!heap.start("resume").child.wait().unwrap().success());
    assert!(!path.exists());
    let empty = fs::File::create(&path).unwrap();
    drop(empty);
    assert!(!heap.start("resume").child.wait().unwrap().success());
    assert!(!heap.start("create").child.wait().unwrap().success());
    assert_eq!(fs::metadata(&path).unwrap().len(), 0);
    fs::remove_file(&path).unwrap();

    fs::write(&path, b"not a SQLite heap").unwrap();
    assert!(!heap.start("resume").child.wait().unwrap().success());
    fs::remove_file(&path).unwrap();

    let mut worker = heap.start("create");
    let ready = worker.ready();
    worker.checkpoint(token(&ready, "nextToken"), true);
    assert!(worker.child.wait().unwrap().success());
    let mut file = OpenOptions::new().append(true).open(&path).unwrap();
    file.write_all(b"corrupt").unwrap();
    drop(file);
    assert!(!heap.start("resume").child.wait().unwrap().success());
}

// Capture stable file bytes while the native worker waits for its next request
// after an acknowledged FULL-synchronous commit. The interrupted writes below
// are constructed from these captures; the fixture does not trace I/O calls.
const WAL_HEADER: usize = 32;
const FRAME_HEADER: usize = 24;

fn be_word(bytes: &[u8]) -> u32 {
    u32::from_be_bytes(bytes[..4].try_into().unwrap())
}

// Read only the framing needed to choose the cuts. The ordinary SQLite
// reopen below is the independent validator of the retained bytes.
fn wal_frames<'a>(main: &[u8], wal: &'a [u8]) -> std::slice::ChunksExact<'a, u8> {
    assert_eq!(&main[..16], b"SQLite format 3\0");
    let page_size = match u16::from_be_bytes(main[16..18].try_into().unwrap()) {
        1 => 65536,
        size => usize::from(size),
    };
    assert!((512..=65536).contains(&page_size) && page_size.is_power_of_two());
    assert!(matches!(be_word(wal), 0x377f_0682 | 0x377f_0683));
    assert_eq!(be_word(&wal[4..]), 3_007_000);
    assert_eq!(be_word(&wal[8..]) as usize, page_size);
    let frames = wal[WAL_HEADER..].chunks_exact(FRAME_HEADER + page_size);
    assert!(frames.remainder().is_empty());
    for frame in frames.clone() {
        assert_ne!(be_word(frame), 0, "WAL page numbers start at one");
        assert_eq!(&frame[8..16], &wal[16..24], "frame salts");
    }
    assert_ne!(
        be_word(&frames.clone().next_back().unwrap()[4..]),
        0,
        "commit frame"
    );
    frames
}

fn check_crash_image(label: &str, main: &[u8], wal: &[u8], expected_token: &str, probe: &str) {
    let image = TempHeap::new(label);
    fs::write(image.path(), main).unwrap();
    if !wal.is_empty() {
        fs::write(image.path().with_extension("sqlite-wal"), wal).unwrap();
    }
    // No shared-memory index or writer handles carry over into this process.
    let mut reader = image.start("resume");
    assert_eq!(reader.ready()["token"], expected_token, "{label}");
    reader.eval(probe, "true");
    reader.send(json!({"op": "close"}));
    assert!(reader.child.wait().unwrap().success());
}

#[test]
fn lost_torn_and_complete_successor_wal_select_the_matching_checkpoint() {
    let heap = TempHeap::new("wal-capture");
    let wal_path = heap.path().with_extension("sqlite-wal");
    let mut seed = heap.start("create");
    let ready = seed.ready();
    seed.eval("globalThis.record = { count: 0, label: 'seed' }; 0", "0");
    seed.checkpoint(token(&ready, "nextToken"), true);
    assert!(seed.child.wait().unwrap().success());

    let mut writer = heap.start("resume");
    let ready = writer.ready();
    let predecessor = token(&ready, "nextToken");
    writer.eval("record.count = 1; record.label = 'before'; 0", "0");
    let committed = writer.checkpoint(predecessor, false);
    let main = fs::read(heap.path()).unwrap();
    let prior_wal = fs::read(&wal_path).unwrap();
    let prior_frames = wal_frames(&main, &prior_wal).len();

    let successor = token(&committed, "nextToken");
    writer.eval("record.count = 2; record.label = 'after'; 0", "0");
    writer.checkpoint(successor, false);
    let wal = fs::read(&wal_path).unwrap();
    assert_eq!(main, fs::read(heap.path()).unwrap(), "unexpected WAL fold");
    assert!(
        wal.starts_with(&prior_wal),
        "successor must extend the committed WAL"
    );
    let mut transaction = wal_frames(&main, &wal).skip(prior_frames);
    let commit = transaction.next_back().unwrap();
    assert!(transaction.all(|frame| be_word(&frame[4..]) == 0));
    let torn_end = wal.len() - (commit.len() - FRAME_HEADER) / 2;
    assert!(torn_end > prior_wal.len() + FRAME_HEADER);
    drop(writer);

    let before = "record.count === 1 && record.label === 'before'";
    let after = "record.count === 2 && record.label === 'after'";
    check_crash_image("lost-wal-suffix", &main, &prior_wal, predecessor, before);
    check_crash_image(
        "torn-commit-frame",
        &main,
        &wal[..torn_end],
        predecessor,
        before,
    );
    check_crash_image("complete-wal-suffix", &main, &wal, successor, after);
}

#[test]
fn complete_wal_recovers_a_partially_folded_changed_heap_page() {
    let heap = TempHeap::new("large-wal-capture");
    let mut seed = heap.start("create");
    let ready = seed.ready();
    let predecessor = token(&ready, "nextToken");
    seed.eval(
        "globalThis.bytes = new Uint8Array(6 * 1024 * 1024); bytes.fill(49); 0",
        "0",
    );
    seed.checkpoint(predecessor, true);
    assert!(seed.child.wait().unwrap().success());
    let mut main = fs::read(heap.path()).unwrap();
    let mut writer = heap.start("resume");
    let ready = writer.ready();
    assert_eq!(ready["token"], predecessor);
    let successor = token(&ready, "nextToken");
    writer.eval("bytes.fill(66); 0", "0");
    writer.checkpoint(successor, false);
    let wal = fs::read(heap.path().with_extension("sqlite-wal")).unwrap();
    let folded = fs::read(heap.path()).unwrap();
    drop(writer);

    check_crash_image(
        "pre-fold-checkpoint",
        &main,
        &[],
        predecessor,
        "bytes.length === 6291456 && bytes[0] === 49 && bytes[bytes.length - 1] === 49 && bytes.indexOf(66) === -1",
    );
    let mut frames = wal_frames(&main, &wal);
    assert!(
        frames.len() > 1000,
        "must exceed the production autocheckpoint threshold"
    );
    // Select a page that the real fold changed. Both halves must contain
    // the old and new guest payload, so a half-page overlay is genuinely torn.
    let (offset, new_page) = frames
        .find_map(|frame| {
            let data = &frame[FRAME_HEADER..];
            let offset = (be_word(frame) as usize - 1) * data.len();
            let range = offset..offset + data.len();
            let old = main.get(range.clone())?;
            let actual = folded.get(range)?;
            let middle = data.len() / 2;
            (actual == data
                && old[middle - 1..=middle] == [49, 49]
                && data[middle - 1..=middle] == [66, 66])
            .then_some((offset, data))
        })
        .expect("a folded WAL page containing changed guest payload");
    let probe = "bytes.length === 6291456 && bytes[0] === 66 && bytes[bytes.length - 1] === 66 && bytes.indexOf(49) === -1";
    check_crash_image("complete-wal-before-fold", &main, &wal, successor, probe);
    let half = new_page.len() / 2;
    main[offset..offset + half].copy_from_slice(&new_page[..half]);
    assert_eq!(&main[offset + half - 1..=offset + half], &[66, 49]);
    check_crash_image("torn-main-page", &main, &wal, successor, probe);
}
