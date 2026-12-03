#![forbid(unsafe_code)]

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

const DRIVER: &str = r#"#![forbid(unsafe_code)]
mod matcher;
mod scratch_collection {
    use std::cell::Cell;
    use std::ops::{Deref, DerefMut};

    #[derive(Clone, Copy, Debug, Default)]
    pub struct Observation {
        pub peak_len: usize,
        pub reservations: usize,
    }

    #[derive(Clone, Copy, Default)]
    struct Run {
        deny_at: Option<usize>,
        observation: Observation,
    }

    thread_local! {
        static RUN: Cell<Option<Run>> = const { Cell::new(None) };
    }

    pub fn observe<T>(deny_at: Option<usize>, run: impl FnOnce() -> T) -> (T, Observation) {
        RUN.set(Some(Run {
            deny_at,
            ..Run::default()
        }));
        let result = run();
        let observation = RUN.take().expect("active observation").observation;
        (result, observation)
    }

    pub struct Vec<T> {
        items: std::vec::Vec<T>,
        created_during_attempt: bool,
    }

    impl<T> Default for Vec<T> {
        fn default() -> Self {
            Self::new()
        }
    }

    #[derive(Debug)]
    pub struct ReservationError;

    impl<T> Vec<T> {
        pub fn new() -> Self {
            Self {
                items: std::vec::Vec::new(),
                created_during_attempt: RUN.get().is_some(),
            }
        }

        pub fn try_reserve(&mut self, count: usize) -> Result<(), ReservationError> {
            if self.created_during_attempt {
                let mut run = RUN.get().expect("reservation during observation");
                run.observation.reservations += 1;
                RUN.set(Some(run));
                if run.deny_at == Some(run.observation.reservations) {
                    return Err(ReservationError);
                }
            }
            self.items.reserve(count);
            Ok(())
        }

        pub fn push(&mut self, item: T) {
            self.items.push(item);
            if self.created_during_attempt {
                let mut run = RUN.get().expect("push during observation");
                run.observation.peak_len = run.observation.peak_len.max(self.items.len());
                RUN.set(Some(run));
            }
        }

        pub fn pop(&mut self) -> Option<T> {
            self.items.pop()
        }
    }

    impl<'a, T> IntoIterator for &'a Vec<T> {
        type Item = &'a T;
        type IntoIter = std::slice::Iter<'a, T>;

        fn into_iter(self) -> Self::IntoIter {
            self.items.iter()
        }
    }

    impl<T> Deref for Vec<T> {
        type Target = [T];

        fn deref(&self) -> &[T] {
            &self.items
        }
    }

    impl<T> DerefMut for Vec<T> {
        fn deref_mut(&mut self) -> &mut [T] {
            &mut self.items
        }
    }
}

use matcher::Term::{Alt, Empty, Literal, Repeat, Seq};
use matcher::{Canonicalize16, Error, Event, Input, Meter, Mode, Options, Program, Resource, Span};
use scratch_collection::observe;

struct Identity;

impl Canonicalize16 for Identity {
    fn canonicalize(&self, _: Mode, ch: u32) -> u32 {
        ch
    }

    fn variants(&self, _: Mode, ch: u32, out: &mut [u32; 4]) -> usize {
        out[0] = ch;
        1
    }
}

#[derive(Debug)]
enum Failure {
    Assertion(&'static str),
    Fixture(Error),
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self::Fixture(error)
    }
}

fn expect(condition: bool, message: &'static str) -> Result<(), Failure> {
    if condition {
        Ok(())
    } else {
        Err(Failure::Assertion(message))
    }
}

fn fixture(count: u32) -> Result<(Program, Input), Failure> {
    let mut meter = Meter::new(100_000, None);
    let program = matcher::compile(
        &[
            Repeat {
                min: count,
                max: Some(count),
                lazy: false,
            },
            Alt,
            Seq,
            Alt,
            Empty,
            Empty,
            Seq,
            Literal(u32::from(b'x')),
            Empty,
            Literal(u32::from(b'a')),
        ],
        Options {
            mode: Mode::Unit,
            i: false,
            m: false,
            s: false,
        },
        &mut meter,
    )?;
    let input = matcher::prepare(
        &vec![u16::from(b'a'); count as usize],
        Mode::Unit,
        &mut meter,
    )?;
    Ok((program, input))
}

fn repeated_attempt(count: u32) -> Result<usize, Failure> {
    let (program, input) = fixture(count)?;
    let mut meter = Meter::new(1_000_000, None);
    let (result, observed) = observe(None, || {
        matcher::attempt(&program, &input, 0, &Identity, &mut meter)
    });
    expect(
        matches!(result, Ok(Some(matched)) if matched.span() == (Span { start: 0, end: count })),
        "expected the full anchored match",
    )?;
    println!(
        "{count} repetitions: peak scratch vector length {}",
        observed.peak_len
    );
    Ok(observed.peak_len)
}

fn stable_collection_length() -> Result<(), Failure> {
    let short = repeated_attempt(64)?;
    let long = repeated_attempt(4096)?;
    expect(
        short > 0 && long == short,
        "scratch vector length grew with repetitions",
    )
}

fn reservation_error() -> Result<(), Failure> {
    let (program, input) = fixture(1)?;
    use Event::{Enter, Fork, Repeat, Start, Visit};
    // Deny the first continuation reservation and then, in a fresh attempt,
    // deny the first choice reservation after the continuation succeeds.
    for (deny_at, paid) in [
        (1, &[Start, Visit, Repeat, Enter][..]),
        (2, &[Start, Visit, Repeat, Enter, Visit, Fork][..]),
    ] {
        let mut trace = [Start; 10];
        let mut meter = Meter::new(100, Some(&mut trace));
        let (result, observed) = observe(Some(deny_at), || {
            matcher::attempt(&program, &input, 0, &Identity, &mut meter)
        });
        let spent = meter.spent() as usize;
        expect(
            matches!(result, Err(Error::Resource(Resource::Allocation))),
            "reservation failure did not surface as Resource::Allocation",
        )?;
        expect(
            observed.reservations == deny_at,
            "reservation failure was retried",
        )?;
        expect(
            trace.get(..spent) == Some(paid),
            "attempt did not stop after the paid event",
        )?;
    }
    Ok(())
}

fn main() {
    let test = std::env::args().nth(1);
    let result = match test.as_deref() {
        Some("stable_collection_length") => stable_collection_length(),
        Some("reservation_error") => reservation_error(),
        _ => std::process::exit(2),
    };
    match result {
        Ok(()) => {}
        Err(Failure::Assertion(message)) => {
            eprintln!("{message}");
            std::process::exit(73);
        }
        Err(Failure::Fixture(error)) => {
            eprintln!("fixture setup failed: {error:?}");
            std::process::exit(2);
        }
    }
}
"#;

struct Scratch(PathBuf);

impl Scratch {
    fn create() -> Result<Self, &'static str> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "pigiron-rematch-scratch-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(_) => return Err("could not create matcher scratch directory"),
            }
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn report(output: &Output) {
    eprint!("{}", String::from_utf8_lossy(&output.stderr));
    print!("{}", String::from_utf8_lossy(&output.stdout));
}

fn run_probe(test: &str) -> Result<(), &'static str> {
    let manifest_dir = option_env!("CARGO_MANIFEST_DIR");
    let source = std::env::var_os("PIGIRON_REMATCH_CANDIDATE")
        .map(PathBuf::from)
        .or_else(|| manifest_dir.map(|directory| Path::new(directory).join("src/lib.rs")))
        .ok_or("could not locate matcher candidate source")?;
    let scratch = Scratch::create()?;
    let matcher = scratch.0.join("matcher.rs");
    fs::copy(&source, &matcher).map_err(|_| "could not copy matcher candidate source")?;
    fs::OpenOptions::new()
        .append(true)
        .open(matcher)
        .and_then(|mut file| file.write_all(b"\nuse crate::scratch_collection::Vec;\n"))
        .map_err(|_| "could not bind test collection in matcher module")?;
    let driver = scratch.0.join("driver.rs");
    fs::write(&driver, DRIVER).map_err(|_| "could not write matcher driver")?;
    let executable = scratch
        .0
        .join(format!("driver{}", std::env::consts::EXE_SUFFIX));
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let build = Command::new(rustc)
        .args(["--edition=2024", "-A", "dead_code"])
        .arg(driver)
        .arg("-o")
        .arg(&executable)
        .output()
        .map_err(|_| "could not start native Rust compiler")?;
    if !build.status.success() {
        report(&build);
        return Err("could not compile matcher scratch driver");
    }
    let result = Command::new(executable)
        .arg(test)
        .output()
        .map_err(|_| "could not start matcher scratch driver")?;
    report(&result);
    match result.status.code() {
        Some(0) => Ok(()),
        Some(73) => Err("specgraph assertion"),
        _ => Err("matcher scratch driver failed"),
    }
}

// check: REMATCH-SCRATCH-1
#[test]
fn scratch_reservations_report_allocation_errors() -> Result<(), &'static str> {
    run_probe("reservation_error")
}

// check: REMATCH-SCRATCH-1
#[test]
fn scratch_collection_length_stays_stable_across_repetition() -> Result<(), &'static str> {
    run_probe("stable_collection_length")
}
