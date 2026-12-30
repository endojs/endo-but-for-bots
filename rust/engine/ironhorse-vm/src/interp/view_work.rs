//! Test-only work probes for IH-U8H-WORK-1. Measure a single guest operation,
//! excluding compilation, relinking, population, and result inspection.

use super::Interp;
use std::cell::Cell;

#[derive(Default, Debug, Clone, Copy, Eq, PartialEq)]
struct Work {
    keys: usize,
    reads: usize,
    largest_scratch_request: usize,
    index_names: usize,
    primitive_coercions: usize,
    raw: u64,
}

#[derive(Clone, Copy)]
struct Probe {
    first: usize,
    end: usize,
    work: Work,
}

thread_local! {
    static ACTIVE: Cell<Option<Probe>> = const { Cell::new(None) };
}

fn record(update: impl FnOnce(&mut Probe)) {
    if let Some(mut probe) = ACTIVE.get() {
        update(&mut probe);
        ACTIVE.set(Some(probe));
    }
}

pub(crate) fn backing_read(start: usize, end: usize) {
    record(|p| {
        if start < p.end && end > p.first && end > start {
            p.work.reads += 1;
        }
    });
}

pub(super) fn indexed_key() {
    record(|p| p.work.keys += 1);
}

pub(super) fn scratch(bytes: usize) {
    record(|p| p.work.largest_scratch_request = p.work.largest_scratch_request.max(bytes));
}

pub(super) fn primitive_coercion() {
    record(|p| p.work.primitive_coercions += 1);
}

/// Count the `ToPrimitive` entries `run` makes.
pub(super) fn primitive_coercions(run: impl FnOnce()) -> usize {
    ACTIVE.set(Some(Probe {
        first: 0,
        end: 0,
        work: Work::default(),
    }));
    run();
    ACTIVE.take().unwrap().work.primitive_coercions
}

fn measure(
    size: usize,
    offset: usize,
    length: usize,
    dense: bool,
    expando: bool,
    op: &str,
) -> Work {
    let mut vm = Interp::new();
    vm.set_slot_ceiling(1_000_000).unwrap();
    vm.set_chunk_ceiling(256 * 1024 * 1024).unwrap();
    let seed = format!(
        "'use strict'; var b = new Uint8Array({size}), v = new Uint8Array(b.buffer, {offset}, {length});
         if ({dense}) {{
             b[0] = 7;
             for (let done = 1; done < b.length; done *= 2) {{
                 b.set(new Uint8Array(b.buffer, 0, Math.min(done, b.length - done)), done);
             }}
             if (b[b.length - 1] !== 7) throw new Error('incomplete seed');
         }} else for (let i = 0; i < b.length; i += 4096) b[i] = 7;
         if ({expando}) v.extra = {{ nested: {{}} }};"
    );
    let (code, names) = ironhorse_compile::compile_atoms(&seed).unwrap();
    vm.link_intrinsics(&crate::parse_symbols(&names));
    let result = vm.run(&code);
    assert!(result.completed, "{:?}", result.halt);
    let (code, names) = ironhorse_compile::compile_atoms(op).unwrap();
    let linked = vm
        .relink_crank(&code, &crate::parse_symbols(&names))
        .unwrap();
    let buffer = vm
        .array_buffers
        .keys()
        .find(|key| vm.array_buffers[key].length as usize == size)
        .unwrap();
    let first = vm.array_buffers[buffer].data.0 as usize;
    let before = vm.symbol_names.len();
    ACTIVE.set(Some(Probe {
        first,
        end: first + size,
        work: Work::default(),
    }));
    let result = vm.run(&linked);
    let mut work = ACTIVE.take().unwrap().work;
    assert!(result.completed, "{:?}", result.halt);
    work.raw = result.meter_raw_this_run;
    work.index_names = vm.symbol_names[before..]
        .iter()
        .filter(|name| name.as_str().is_some_and(|s| s.parse::<u32>().is_ok()))
        .count();
    work
}

const HARDEN: &str = "'use strict'; harden(v); 'ok';";

#[test]
fn indexed_work_controls() {
    let keys = measure(
        8,
        0,
        8,
        false,
        false,
        "'use strict'; Reflect.ownKeys(v).length;",
    );
    assert_eq!(keys.keys, 8);
    assert!(keys.largest_scratch_request > 0);
    assert!(measure(8, 0, 8, false, false, "'use strict'; v[0];").reads > 0);
    let small = measure(8, 0, 8, false, false, HARDEN);
    assert_eq!((small.keys, small.reads, small.index_names), (0, 0, 0));
    assert!(measure(8, 0, 8, false, true, HARDEN).raw > small.raw);
}

#[test]
#[ignore = "explicit U1 native 100 MiB work matrix"]
fn hardening_work_is_independent_of_indexed_storage() {
    const MIB: usize = 1024 * 1024;
    for expando in [false, true] {
        let expected = measure(8, 0, 8, false, expando, HARDEN);
        // Pin U1 receipts for this exact native script independently of size.
        assert_eq!(expected.raw, if expando { 23_286_400 } else { 22_956_064 });
        assert_eq!(
            (expected.keys, expected.reads, expected.index_names),
            (0, 0, 0)
        );
        for (size, offset, length) in [
            (8, 0, 8),
            (MIB, 0, MIB),
            (100 * MIB, 0, 100 * MIB),
            (100 * MIB, 4096, 8),
        ] {
            for dense in [false, true] {
                let work = measure(size, offset, length, dense, expando, HARDEN);
                eprintln!("size={size} offset={offset} length={length} dense={dense} expando={expando} {work:?}");
                assert_eq!(work, expected);
            }
        }
    }
}

/// Measure `op` over an immutable buffer `buf` of `size` bytes (every 4096th
/// byte set) and a `Uint8Array` view `v` over it, counting the indexed keys
/// enumerated and the backing reads `op` makes.
fn measure_immutable(size: usize, op: &str) -> Work {
    let mut vm = Interp::new();
    vm.set_slot_ceiling(1_000_000).unwrap();
    vm.set_chunk_ceiling(256 * 1024 * 1024).unwrap();
    let seed = format!(
        "'use strict'; var m = new Uint8Array({size});
         for (let i = 0; i < m.length; i += 4096) m[i] = 7;
         var buf = m.buffer.transferToImmutable(), v = new Uint8Array(buf);
         if (!buf.immutable || v[0] !== 7) throw new Error('not immutable');"
    );
    let (code, names) = ironhorse_compile::compile_atoms(&seed).unwrap();
    vm.link_intrinsics(&crate::parse_symbols(&names));
    let result = vm.run(&code);
    assert!(result.completed, "{:?}", result.halt);
    let (code, names) = ironhorse_compile::compile_atoms(op).unwrap();
    let linked = vm
        .relink_crank(&code, &crate::parse_symbols(&names))
        .unwrap();
    let buffer = *vm
        .immutable_buffers
        .iter()
        .next()
        .expect("one immutable buffer");
    let first = vm.array_buffers[&buffer].data.0 as usize;
    ACTIVE.set(Some(Probe {
        first,
        end: first + size,
        work: Work::default(),
    }));
    let result = vm.run(&linked);
    let mut work = ACTIVE.take().unwrap().work;
    assert!(result.completed, "{:?}", result.halt);
    work.raw = result.meter_raw_this_run;
    work
}

/// Freezing or hardening an immutable buffer, or a view over one, and
/// testing either for integrity, reads the immutable bit: it enumerates no
/// index and reads no backing byte, and a 3 MiB buffer costs what an 8-byte
/// one does.
#[test]
fn immutable_buffer_integrity_is_independent_of_its_size() {
    const MIB: usize = 1024 * 1024;
    for op in [
        "'use strict'; Object.freeze(buf); Object.isFrozen(buf) || (() => { throw 0; })(); 'ok';",
        "'use strict'; Object.freeze(v); Object.isFrozen(v) || (() => { throw 0; })(); 'ok';",
        "'use strict'; Object.seal(v); Object.isSealed(v) || (() => { throw 0; })(); 'ok';",
        "'use strict'; Object.preventExtensions(v); Object.isFrozen(v) || (() => { throw 0; })(); 'ok';",
        "'use strict'; harden(buf); 'ok';",
        "'use strict'; harden(v); Object.isFrozen(v) || (() => { throw 0; })(); 'ok';",
    ] {
        let small = measure_immutable(8, op);
        let large = measure_immutable(3 * MIB, op);
        assert_eq!((small.keys, small.reads), (0, 0), "{op}");
        assert_eq!(large, small, "{op}");
    }
}

/// The immutable bit refuses writes through every surface, and an element
/// reads as a frozen data property.
#[test]
fn immutable_buffer_refuses_writes() {
    let work = measure_immutable(
        8,
        "'use strict';
         const d = Object.getOwnPropertyDescriptor(v, 0);
         if (d.writable || d.configurable || !d.enumerable || d.value !== 7) throw new Error('descriptor');
         const throws = (f) => { try { f(); } catch (e) { if (e instanceof TypeError) return; throw e; } throw new Error('no throw: ' + f); };
         throws(() => { v[0] = 1; });
         throws(() => v.fill(1));
         throws(() => v.set([1]));
         throws(() => v.reverse());
         throws(() => v.sort());
         throws(() => v.copyWithin(0, 1));
         throws(() => new DataView(buf).setUint8(0, 1));
         throws(() => buf.transfer());
         throws(() => buf.transferToImmutable());
         throws(() => buf.resize(0));
         throws(() => Object.defineProperty(v, 0, { value: 1 }));
         Object.defineProperty(v, 0, { value: 7 });
         if (Reflect.set(v, 0, 1) !== false) throw new Error('Reflect.set');
         if (v[0] !== 7 || v.subarray(0, 1)[0] !== 7) throw new Error('changed');
         const s = buf.sliceToImmutable(0, 1);
         if (!s.immutable || s.byteLength !== 1 || buf.slice(0, 1).immutable) throw new Error('slice');
         'ok';",
    );
    assert_eq!(work.keys, 0);
}
