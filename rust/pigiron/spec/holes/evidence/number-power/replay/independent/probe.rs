#![forbid(unsafe_code)]

use pigiron_number_power::exponentiate;

// check: NUMBER-POWER-FINITE-1
#[test]
fn independent_pinned_fdlibm_corpus() -> Result<(), &'static str> {
    let file = std::fs::read_to_string(std::env::var("POWER_REVIEW_CORPUS").unwrap()).unwrap();
    let mut mismatches = 0;
    for line in file.lines() {
        let mut words = line.split_ascii_whitespace();
        let mut next = || u64::from_str_radix(words.next().unwrap(), 16).unwrap();
        let (x, y, expected) = (next(), next(), next());
        let got = exponentiate(x, y);
        if got != expected {
            mismatches += 1;
            if mismatches <= 30 {
                eprintln!("power-probe {x:016x} {y:016x} {expected:016x} {got:016x}");
            }
        }
    }
    eprintln!("probe mismatches {mismatches}");
    if mismatches == 0 { Ok(()) } else { Err("specgraph assertion") }
}
