#![forbid(unsafe_code)]

use pigiron_bigint_representation::{view_limbs, view_payload};
use std::hint::black_box;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

const CHILD_MODE: &str = "PIGIRON_BIGINT_BOUNDED_WORK_ENTRY";

fn exercise(entry: &str) -> Result<(), &'static str> {
    const REPEATS: usize = 1 << 15;
    const WORDS: usize = 1 << 20;
    let mut bytes = vec![0; WORDS * 4 + 1];
    bytes[1] = 0xab;
    let mut words = vec![0; WORDS];
    words[WORDS - 1] = 0xab00_0000;
    let payload = view_payload(&bytes).map_err(|_| "specgraph assertion")?;
    let limbs = view_limbs(false, &words).map_err(|_| "specgraph assertion")?;

    match entry {
        "payload" => {
            for _ in 0..REPEATS {
                black_box(view_payload(black_box(&bytes)).map_err(|_| "specgraph assertion")?);
            }
        }
        "limbs" => {
            for _ in 0..REPEATS {
                black_box(view_limbs(false, black_box(&words)).map_err(|_| "specgraph assertion")?);
            }
        }
        "import" => {
            for _ in 0..REPEATS {
                black_box(payload.import_window(black_box(WORDS as u64), &mut []))
                    .map_err(|_| "specgraph assertion")?;
                let mut word = [0];
                black_box(payload.import_window(black_box(0), black_box(&mut word)))
                    .map_err(|_| "specgraph assertion")?;
                black_box(word);
            }
        }
        "export" => {
            for _ in 0..REPEATS {
                black_box(limbs.export_window(black_box(bytes.len() as u64), &mut []))
                    .map_err(|_| "specgraph assertion")?;
                let mut byte = [0];
                black_box(limbs.export_window(black_box(0), black_box(&mut byte)))
                    .map_err(|_| "specgraph assertion")?;
                black_box(byte);
            }
        }
        _ => return Err("unknown resource probe entry point"),
    }
    Ok(())
}

// check: BIGINT-REPR-BOUNDS-1
#[test]
fn small_windows_and_checked_views_have_constant_setup() -> Result<(), &'static str> {
    if let Ok(entry) = std::env::var(CHILD_MODE) {
        return exercise(&entry);
    }
    let executable = std::env::current_exe().map_err(|_| "could not locate resource probe")?;
    for entry in ["payload", "limbs", "import", "export"] {
        // Limit CPU time in the child so CPU contention cannot consume the budget.
        let mut child = Command::new("/bin/sh")
            .args(["-c", "ulimit -t 2 && exec \"$@\"", "resource-probe"])
            .arg(&executable)
            .args([
                "--exact",
                "small_windows_and_checked_views_have_constant_setup",
            ])
            .env(CHILD_MODE, entry)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "could not launch resource probe")?;
        // The deadline only cleans up a stalled subprocess. It is not a CPU verdict.
        let deadline = Instant::now() + Duration::from_secs(10);
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if Instant::now() < deadline => sleep(Duration::from_millis(10)),
                result => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return if result.is_err() {
                        Err("could not wait for resource probe")
                    } else {
                        Err("resource probe exceeded wall-clock cleanup deadline")
                    };
                }
            }
        };
        if status.code().is_none() || status.code() == Some(101) {
            eprintln!("{entry}: {status}");
            return Err("specgraph assertion");
        }
        if !status.success() {
            return Err("resource probe subprocess failed");
        }
    }
    Ok(())
}
