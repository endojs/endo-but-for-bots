//! Timing probe for string concatenation shapes (designs/ironhorse-string-ropes.md
//! § Measurements). Not a test: it prints the median wall time of `--repeat`
//! runs and the raw meter index of one run, for one shape at one size.
//!
//!   cargo run --release -p ironhorse-vm --example string_probe -- <shape> <units> [--repeat N]
//!
//! Shapes: `plus_eq` (`s += 'x'` until `s` holds `units` code units),
//! `template` (`s = \`${s}x\`` likewise), `join` (push `units` one-unit
//! strings, then `a.join('')`), `tpl3` (one `\`${a}-${b}-${c}\`` of three
//! `units / 3`-unit operands, 100 times), `concat_const` (#1719's probe:
//! `t = s + 'x'` with a 1,024-unit `s`, `units` times), `short` (`t = 'abc' +
//! 'def' + i`, below the rope threshold, `units` times) and `reread` (one
//! 65,536-unit string built by a single `+`, then `charCodeAt` `units` times).
use ironhorse_vm::{parse_symbols, Interp};
use std::time::Instant;

fn source(shape: &str, units: usize) -> String {
    match shape {
        "plus_eq" => format!("var s=''; for (var i=0;i<{units};i++) s += 'x'; s.length"),
        "template" => format!("var s=''; for (var i=0;i<{units};i++) s = `${{s}}x`; s.length"),
        "join" => {
            format!("var a=[]; for (var i=0;i<{units};i++) a.push('x'); var s=a.join(''); s.length")
        }
        "tpl3" => {
            let third = units / 3;
            format!(
                "var a='a'.repeat({third}), b='b'.repeat({third}), c='c'.repeat({third}), t; \
                 for (var i=0;i<100;i++) t = `${{a}}-${{b}}-${{c}}`; t.length"
            )
        }
        "concat_const" => format!(
            "var s='x'.repeat(1024), t=''; for (var i=0;i<{units};i++) t = s + 'x'; t.length"
        ),
        "short" => format!("var t; for (var i=0;i<{units};i++) t = 'abc' + 'def' + i; t.length"),
        "reread" => format!(
            "var s='x'.repeat(65535) + 'y', n=0; for (var i=0;i<{units};i++) n += s.charCodeAt(i & 65535); n"
        ),
        other => panic!("unknown shape {other}"),
    }
}

fn once(code: &[u8], symbols: &[u8]) -> (f64, u64, String) {
    let mut vm = Interp::new();
    let code = vm.relink_crank(code, &parse_symbols(symbols)).unwrap();
    let before = vm.meter_index();
    let start = Instant::now();
    let out = vm.run(&code);
    let elapsed = start.elapsed().as_secs_f64() * 1e3;
    assert!(out.completed, "{:?}", out.halt);
    (elapsed, vm.meter_index() - before, out.result)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let shape = args.first().expect("shape").clone();
    let units: usize = args.get(1).expect("units").parse().unwrap();
    let repeat: usize = match args.iter().position(|a| a == "--repeat") {
        Some(i) => args[i + 1].parse().unwrap(),
        None => 3,
    };
    let (code, symbols) = ironhorse_compile::compile_atoms(&source(&shape, units)).unwrap();
    let mut times = Vec::new();
    let mut meter = 0;
    let mut result = String::new();
    for _ in 0..repeat {
        let (ms, raw, res) = once(&code, &symbols);
        times.push(ms);
        meter = raw;
        result = res;
    }
    times.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let median = times[times.len() / 2];
    println!(
        "{shape}\t{units}\tmedian_ms={median:.1}\tmin_ms={:.1}\tmeter_raw={meter}\tresult={result}",
        times[0]
    );
}
