//! `harden` of ordinary objects and functions takes the one-pass ordinary
//! walk in `harden_freeze_and_traverse` instead of the internal-method seam.
//!
//! The seam spells every key of every object as a fresh string twice, once
//! for each of its two passes, so it allocated chunk bytes in proportion to
//! the keys it froze. The ordinary walk stamps the property slots in place
//! and allocates no chunk at all: the first pin measures that.
//!
//! The second pin holds the ordinary walk to the seam's results. Each graph
//! below was hardened on the seam alone (the parent commit, before the
//! ordinary walk existed), and the raw meter the `harden` crank charged and
//! a description of every reached object (prototype identity, `isFrozen`,
//! own keys in order, and each descriptor's attributes and value identity)
//! were recorded here. The ordinary walk must reproduce both exactly, so it
//! charges what the seam charged, in the same order, and freezes to the same
//! descriptors. Hardening reaches `Object.prototype` and the intrinsics
//! behind it, so the meter figures cover them as well.
//!
//! Set `IRONHORSE_HARDEN_ONE_PASS_REPORT=1` to print the measurements
//! instead of asserting them (how the recorded figures were taken).
mod common;
use common::TestCompiler;

use ironhorse_vm::{parse_symbols, Interp, RunOutcome};

struct Cranks {
    machine: Interp,
}

impl Cranks {
    fn new() -> Self {
        let mut machine = Interp::new();
        machine.set_source_compiler(std::rc::Rc::new(TestCompiler));
        machine.set_slot_ceiling(1_000_000).expect("slot ceiling");
        machine
            .set_chunk_ceiling(256 * 1024 * 1024)
            .expect("chunk ceiling");
        Cranks { machine }
    }

    fn run(&mut self, source: &str) -> RunOutcome {
        let machine = &mut self.machine;
        let (code, symbols) =
            ironhorse_compile::compile_atoms_goal(source, ironhorse_compile::Goal::Script, false)
                .expect("compiles");
        let names = parse_symbols(&symbols);
        let code = if machine.program_symbol_names().is_empty() {
            machine.link_intrinsics(&names);
            code
        } else {
            machine.relink_crank(&code, &names).expect("relinks")
        };
        let outcome = machine.run(&code);
        assert!(outcome.completed, "{source:.80}: {:?}", outcome.halt);
        outcome
    }
}

/// Describe every object reachable from `x` through own property values and
/// accessors, without following prototypes: one line per object.
const DESCRIBE: &str = r#"
(function () {
  var seen = [];
  function id(v) {
    if (typeof v === 'symbol') return 'sym';
    if ((typeof v !== 'object' && typeof v !== 'function') || v === null) {
      return typeof v + ':' + String(v);
    }
    var i = seen.indexOf(v);
    if (i < 0) { seen.push(v); i = seen.length - 1; }
    return '#' + i;
  }
  function protoId(v) {
    if (v === null) return 'null';
    var i = seen.indexOf(v);
    return i < 0 ? 'p' : '#' + i;
  }
  id(x);
  var out = [];
  for (var n = 0; n < seen.length; n = n + 1) {
    var o = seen[n];
    var line = [protoId(Object.getPrototypeOf(o)), String(Object.isFrozen(o))];
    var keys = Reflect.ownKeys(o);
    for (var k = 0; k < keys.length; k = k + 1) {
      var d = Reflect.getOwnPropertyDescriptor(o, keys[k]);
      var shape = 'value' in d
        ? 'v' + id(d.value) + (d.writable ? 'w' : '-')
        : 'g' + id(d.get) + 's' + id(d.set);
      line.push(String(keys[k]) + '=' + shape + (d.enumerable ? 'e' : '-') +
        (d.configurable ? 'c' : '-'));
    }
    out.push(line.join(' '));
  }
  return out.join('\n');
})()
"#;

/// The fixture's maker shape: a record of seven methods over captured state.
const METHODS: &str = "(function () {
  var count = 0;
  var log = [];
  return {
    increment: function () { count = count + 1; return count; },
    decrement: function () { count = count - 1; return count; },
    add: function (n) { count = count + n; return count; },
    get: function () { return count; },
    reset: function () { count = 0; return count; },
    record: function (v) { log.push(v); return log.length; },
    size: function () { return log.length; },
  };
})()";

const GRAPHS: [(&str, &str); 9] = [
    ("data", "({ a: 1, b: 's', c: { d: 2 }, e: null, f: true, g: [1, { h: 3 }] })"),
    ("methods", METHODS),
    (
        "accessor",
        "({ get v() { return 1; }, set v(x) {}, get only() { return 2; }, w: { z: 1 } })",
    ),
    (
        "null-prototype",
        "(function () { var o = Object.create(null); o.a = { b: 1 }; o.f = function () {}; return o; })()",
    ),
    (
        "frozen",
        "Object.freeze({ a: { b: 1 }, c: function () {}, d: Object.freeze({ e: 2 }) })",
    ),
    (
        "cycle",
        "(function () { var a = {}; var b = { a: a }; a.b = b; a.self = a; return a; })()",
    ),
    (
        "class-and-symbols",
        "(function () { class C { m() { return 1; } static s() {} } var k = Symbol('k'); var o = new C(); o[k] = function () {}; o.k2 = k; return o; })()",
    ),
    (
        "function-edits",
        "(function () { function f(a, b) {} delete f.name; f.extra = { y: 1 }; Object.defineProperty(f, 'length', { value: 9 }); return f; })()",
    ),
    ("proxy-root", "new Proxy({ a: { b: 1 }, f: function () {} }, {})"),
];

/// (name, raw meter of the `harden(x)` crank) as the seam charged it.
const SEAM_METER_RAW: [(&str, u64); 9] = [
    ("data", 24964328),
    ("methods", 14576536),
    ("accessor", 12524776),
    ("null-prototype", 12192984),
    ("frozen", 12391480),
    ("cycle", 11795976),
    ("class-and-symbols", 13053624),
    ("function-edits", 11994488),
    ("proxy-root", 13045472),
];

/// (name, description after `harden(x)`) as the seam left it.
const SEAM_DESCRIPTIONS: [(&str, &str); 9] = [
    ("data", "p true a=vnumber:1-e- b=vstring:s-e- c=v#1-e- e=vobject:null-e- f=vboolean:true-e- g=v#2-e-\np true d=vnumber:2-e-\np true 0=vnumber:1-e- 1=v#3-e- length=vnumber:2---\np true h=vnumber:3-e-"),
    ("methods", "p true increment=v#1-e- decrement=v#2-e- add=v#3-e- get=v#4-e- reset=v#5-e- record=v#6-e- size=v#7-e-\np true length=vnumber:0--- name=vstring:increment--- prototype=v#8--- caller=vundefined:undefined---\np true length=vnumber:0--- name=vstring:decrement--- prototype=v#9--- caller=vundefined:undefined---\np true length=vnumber:1--- name=vstring:add--- prototype=v#10--- caller=vundefined:undefined---\np true length=vnumber:0--- name=vstring:get--- prototype=v#11--- caller=vundefined:undefined---\np true length=vnumber:0--- name=vstring:reset--- prototype=v#12--- caller=vundefined:undefined---\np true length=vnumber:1--- name=vstring:record--- prototype=v#13--- caller=vundefined:undefined---\np true length=vnumber:0--- name=vstring:size--- prototype=v#14--- caller=vundefined:undefined---\np true\np true\np true\np true\np true\np true\np true"),
    ("accessor", "p true v=g#1s#2e- only=g#3sundefined:undefinede- w=v#4-e-\np true length=vnumber:0--- name=vstring:get v--- caller=vundefined:undefined---\np true length=vnumber:1--- name=vstring:set v--- caller=vundefined:undefined---\np true length=vnumber:0--- name=vstring:get only--- caller=vundefined:undefined---\np true z=vnumber:1-e-"),
    ("null-prototype", "null true a=v#1-e- f=v#2-e-\np true b=vnumber:1-e-\np true length=vnumber:0--- name=vstring:--- prototype=v#3--- caller=vundefined:undefined---\np true"),
    ("frozen", "p true a=v#1-e- c=v#2-e- d=v#3-e-\np true b=vnumber:1-e-\np true length=vnumber:0--- name=vstring:c--- prototype=v#4--- caller=vundefined:undefined---\np true e=vnumber:2-e-\np true"),
    ("cycle", "p true b=v#1-e- self=v#0-e-\np true a=v#0-e-"),
    ("class-and-symbols", "p true k2=vsym-e- Symbol(k)=v#1-e-\np true length=vnumber:0--- name=vstring:--- prototype=v#2--- caller=vundefined:undefined---\np true constructor=v#1---"),
    ("function-edits", "p true length=vnumber:9--- prototype=v#1--- caller=vundefined:undefined--- extra=v#2-e-\np true\np true y=vnumber:1-e-"),
    ("proxy-root", "p true a=v#1-e- f=v#2-e-\np true b=vnumber:1-e-\np true length=vnumber:0--- name=vstring:f--- prototype=v#3--- caller=vundefined:undefined---\np true"),
];

struct Measured {
    meter_raw: u64,
    harden_chunk_bytes: i64,
    control_chunk_bytes: i64,
    description: String,
}

fn measure(source: &str) -> Measured {
    let mut cranks = Cranks::new();
    cranks.run(&format!("var x = {source}; 0"));
    // The control crank does everything the harden crank does but harden.
    let before = cranks.machine.chunks().byte_size() as i64;
    cranks.run("Object.isFrozen(x); 0");
    let control_chunk_bytes = cranks.machine.chunks().byte_size() as i64 - before;
    let before = cranks.machine.chunks().byte_size() as i64;
    let outcome = cranks.run("harden(x); 0");
    let harden_chunk_bytes = cranks.machine.chunks().byte_size() as i64 - before;
    let description = cranks.run(DESCRIBE).result;
    Measured {
        meter_raw: outcome.meter_raw_this_run,
        harden_chunk_bytes,
        control_chunk_bytes,
        description,
    }
}

fn report_only() -> bool {
    std::env::var_os("IRONHORSE_HARDEN_ONE_PASS_REPORT").is_some()
}

fn on_big_stack<F: FnOnce() + Send + 'static>(f: F) {
    std::thread::Builder::new()
        .stack_size(ironhorse_vm::NATIVE_STACK_BYTES)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn hardening_ordinary_objects_allocates_no_key_strings() {
    on_big_stack(|| {
        // Graphs of ordinary objects and functions only: an array (`data`) or a
        // proxy still takes the seam.
        for (name, source) in [GRAPHS[1], GRAPHS[2], GRAPHS[5], GRAPHS[6], GRAPHS[7]] {
            let measured = measure(source);
            if report_only() {
                eprintln!(
                    "{name}: harden_chunk_bytes={} control_chunk_bytes={}",
                    measured.harden_chunk_bytes, measured.control_chunk_bytes
                );
                continue;
            }
            assert_eq!(
                measured.harden_chunk_bytes, measured.control_chunk_bytes,
                "{name}: harden allocated chunk bytes beyond its control crank"
            );
        }
    });
}

#[test]
fn the_ordinary_walk_charges_and_freezes_as_the_seam_did() {
    on_big_stack(|| {
        for (index, (name, source)) in GRAPHS.into_iter().enumerate() {
            let measured = measure(source);
            if report_only() {
                eprintln!("    (\"{name}\", {}),", measured.meter_raw);
                eprintln!("    (\"{name}\", {:?}),", measured.description);
                continue;
            }
            assert_eq!(SEAM_METER_RAW[index].0, name);
            assert_eq!(SEAM_DESCRIPTIONS[index].0, name);
            assert_eq!(
                measured.meter_raw, SEAM_METER_RAW[index].1,
                "{name}: raw meter of the harden crank"
            );
            assert_eq!(
                measured.description, SEAM_DESCRIPTIONS[index].1,
                "{name}: descriptors after harden"
            );
        }
    });
}
