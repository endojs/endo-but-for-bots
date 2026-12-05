// Hardened closure objects: the benchmark's one source.
// The driver (ironhorse-262/tests/hardened_closures_bench.rs) prepends
//   var VARIANT = '<variant>', PHASE = '<phase>', SIZE = <n>;
// and checks that Iron Horse and XS complete with the same result string.
//
// Variants, each doing the same work:
//   closures  makers returning harden({ ...seven methods }), each method a
//             fresh closure over the instance's own state (the subject);
//   unfrozen  the same makers without harden;
//   class     hardened classes with private fields and prototype methods;
//   record    one hardened methods record per kind, state passed explicitly.
// Every variant has three kinds with the same seven method names in the same
// order (getId, getCount, getTotal, increment, reset, bump, absorb), each
// kind with its own method code.
//
// Phases:
//   empty      no instances: the fixed cost of a run, to subtract;
//   construct  make SIZE instances and keep them;
//   calls      construct, then four rounds of calls over every instance at a
//              site that only ever sees one kind;
//   poly       the same, with instances of three kinds at one site;
//   churn      make SIZE instances, keeping at most the last 32 alive.
(function () {
  'use strict';

  function makeCounter(id, start) {
    let count = start;
    let total = 0;
    const self = harden({
      getId() { return id; },
      getCount() { return count; },
      getTotal() { return total; },
      increment(delta) { count += delta; total += delta; return count; },
      reset() { const old = count; count = 0; return old; },
      bump() { return self.increment(1) + self.getCount(); },
      absorb(other) { count += other.reset(); return count; },
    });
    return self;
  }
  function makeAccount(id, start) {
    let balance = start;
    let deposits = 0;
    const self = harden({
      getId() { return id; },
      getCount() { return balance; },
      getTotal() { return deposits; },
      increment(amount) { balance += amount; deposits += 1; return balance; },
      reset() { const old = balance; balance = 0; return old; },
      bump() { return self.increment(2) + self.getTotal(); },
      absorb(other) { balance += other.reset(); return balance; },
    });
    return self;
  }
  function makeGauge(id, start) {
    let level = start;
    let peak = start;
    const self = harden({
      getId() { return id; },
      getCount() { return level; },
      getTotal() { return peak; },
      increment(step) { level += step; if (level > peak) peak = level; return level; },
      reset() { const old = level; level = 0; return old; },
      bump() { return self.increment(3) - self.getId(); },
      absorb(other) { level += other.reset(); return level; },
    });
    return self;
  }

  function makeCounterUnfrozen(id, start) {
    let count = start;
    let total = 0;
    const self = {
      getId() { return id; },
      getCount() { return count; },
      getTotal() { return total; },
      increment(delta) { count += delta; total += delta; return count; },
      reset() { const old = count; count = 0; return old; },
      bump() { return self.increment(1) + self.getCount(); },
      absorb(other) { count += other.reset(); return count; },
    };
    return self;
  }
  function makeAccountUnfrozen(id, start) {
    let balance = start;
    let deposits = 0;
    const self = {
      getId() { return id; },
      getCount() { return balance; },
      getTotal() { return deposits; },
      increment(amount) { balance += amount; deposits += 1; return balance; },
      reset() { const old = balance; balance = 0; return old; },
      bump() { return self.increment(2) + self.getTotal(); },
      absorb(other) { balance += other.reset(); return balance; },
    };
    return self;
  }
  function makeGaugeUnfrozen(id, start) {
    let level = start;
    let peak = start;
    const self = {
      getId() { return id; },
      getCount() { return level; },
      getTotal() { return peak; },
      increment(step) { level += step; if (level > peak) peak = level; return level; },
      reset() { const old = level; level = 0; return old; },
      bump() { return self.increment(3) - self.getId(); },
      absorb(other) { level += other.reset(); return level; },
    };
    return self;
  }

  class Counter {
    #id; #count; #total;
    constructor(id, start) { this.#id = id; this.#count = start; this.#total = 0; harden(this); }
    getId() { return this.#id; }
    getCount() { return this.#count; }
    getTotal() { return this.#total; }
    increment(delta) { this.#count += delta; this.#total += delta; return this.#count; }
    reset() { const old = this.#count; this.#count = 0; return old; }
    bump() { return this.increment(1) + this.getCount(); }
    absorb(other) { this.#count += other.reset(); return this.#count; }
  }
  class Account {
    #id; #balance; #deposits;
    constructor(id, start) { this.#id = id; this.#balance = start; this.#deposits = 0; harden(this); }
    getId() { return this.#id; }
    getCount() { return this.#balance; }
    getTotal() { return this.#deposits; }
    increment(amount) { this.#balance += amount; this.#deposits += 1; return this.#balance; }
    reset() { const old = this.#balance; this.#balance = 0; return old; }
    bump() { return this.increment(2) + this.getTotal(); }
    absorb(other) { this.#balance += other.reset(); return this.#balance; }
  }
  class Gauge {
    #id; #level; #peak;
    constructor(id, start) { this.#id = id; this.#level = start; this.#peak = start; harden(this); }
    getId() { return this.#id; }
    getCount() { return this.#level; }
    getTotal() { return this.#peak; }
    increment(step) { this.#level += step; if (this.#level > this.#peak) this.#peak = this.#level; return this.#level; }
    reset() { const old = this.#level; this.#level = 0; return old; }
    bump() { return this.increment(3) - this.getId(); }
    absorb(other) { this.#level += other.reset(); return this.#level; }
  }
  harden([Counter, Account, Gauge]);

  // State records carry their kind's shared methods as `methods`; a call is
  // `state.methods.name(state, ...)`.
  const counterMethods = harden({
    getId(s) { return s.id; },
    getCount(s) { return s.count; },
    getTotal(s) { return s.total; },
    increment(s, delta) { s.count += delta; s.total += delta; return s.count; },
    reset(s) { const old = s.count; s.count = 0; return old; },
    bump(s) { return counterMethods.increment(s, 1) + counterMethods.getCount(s); },
    absorb(s, other) { s.count += other.methods.reset(other); return s.count; },
  });
  const accountMethods = harden({
    getId(s) { return s.id; },
    getCount(s) { return s.count; },
    getTotal(s) { return s.total; },
    increment(s, amount) { s.count += amount; s.total += 1; return s.count; },
    reset(s) { const old = s.count; s.count = 0; return old; },
    bump(s) { return accountMethods.increment(s, 2) + accountMethods.getTotal(s); },
    absorb(s, other) { s.count += other.methods.reset(other); return s.count; },
  });
  const gaugeMethods = harden({
    getId(s) { return s.id; },
    getCount(s) { return s.count; },
    getTotal(s) { return s.total; },
    increment(s, step) { s.count += step; if (s.count > s.total) s.total = s.count; return s.count; },
    reset(s) { const old = s.count; s.count = 0; return old; },
    bump(s) { return gaugeMethods.increment(s, 3) - gaugeMethods.getId(s); },
    absorb(s, other) { s.count += other.methods.reset(other); return s.count; },
  });
  function makeCounterRecord(id, start) { return { methods: counterMethods, id, count: start, total: 0 }; }
  function makeAccountRecord(id, start) { return { methods: accountMethods, id, count: start, total: 0 }; }
  function makeGaugeRecord(id, start) { return { methods: gaugeMethods, id, count: start, total: start }; }

  // Each variant's three makers, in kind order, and its call site. The call
  // sites are separate functions per variant so each site sees only its own
  // variant's objects.
  const variants = {
    closures: {
      makers: [makeCounter, makeAccount, makeGauge],
      exercise(o, i, other) {
        let h = o.increment(i & 7);
        h = (h * 31 + o.getCount()) | 0;
        h = (h * 31 + o.bump()) | 0;
        h = (h * 31 + o.getTotal()) | 0;
        h = (h * 31 + o.getId()) | 0;
        if ((i & 15) === 0) h = (h * 31 + o.absorb(other)) | 0;
        return h;
      },
    },
    unfrozen: {
      makers: [makeCounterUnfrozen, makeAccountUnfrozen, makeGaugeUnfrozen],
      exercise(o, i, other) {
        let h = o.increment(i & 7);
        h = (h * 31 + o.getCount()) | 0;
        h = (h * 31 + o.bump()) | 0;
        h = (h * 31 + o.getTotal()) | 0;
        h = (h * 31 + o.getId()) | 0;
        if ((i & 15) === 0) h = (h * 31 + o.absorb(other)) | 0;
        return h;
      },
    },
    class: {
      makers: [
        (id, start) => new Counter(id, start),
        (id, start) => new Account(id, start),
        (id, start) => new Gauge(id, start),
      ],
      exercise(o, i, other) {
        let h = o.increment(i & 7);
        h = (h * 31 + o.getCount()) | 0;
        h = (h * 31 + o.bump()) | 0;
        h = (h * 31 + o.getTotal()) | 0;
        h = (h * 31 + o.getId()) | 0;
        if ((i & 15) === 0) h = (h * 31 + o.absorb(other)) | 0;
        return h;
      },
    },
    record: {
      makers: [makeCounterRecord, makeAccountRecord, makeGaugeRecord],
      exercise(o, i, other) {
        const m = o.methods;
        let h = m.increment(o, i & 7);
        h = (h * 31 + m.getCount(o)) | 0;
        h = (h * 31 + m.bump(o)) | 0;
        h = (h * 31 + m.getTotal(o)) | 0;
        h = (h * 31 + m.getId(o)) | 0;
        if ((i & 15) === 0) h = (h * 31 + m.absorb(o, other)) | 0;
        return h;
      },
    },
  };

  const variant = variants[VARIANT];
  const makers = variant.makers;
  const exercise = variant.exercise;
  const ROUNDS = 4;

  // Instance i is of kind 0 for one-kind phases, and of kind i % 3 otherwise;
  // its starting state is a function of i alone.
  function construct(size, kinds) {
    const instances = [];
    for (let i = 0; i < size; i += 1) {
      instances.push(makers[kinds === 1 ? 0 : i % 3](i, i & 255));
    }
    return instances;
  }

  function run() {
    if (PHASE === 'empty') {
      return 0;
    }
    if (PHASE === 'construct') {
      const instances = construct(SIZE, 1);
      // Probe the instances the way every variant can: through a call site.
      let h = instances.length;
      for (let i = 0; i < instances.length; i += 97) {
        h = (h * 31 + exercise(instances[i], i, instances[0])) | 0;
      }
      return h;
    }
    if (PHASE === 'calls' || PHASE === 'poly') {
      const instances = construct(SIZE, PHASE === 'calls' ? 1 : 3);
      // `other` is the next instance of the same kind, so absorb always
      // receives its own kind, as an object's own methods expect.
      const stride = PHASE === 'calls' ? 1 : 3;
      let h = 0;
      for (let round = 0; round < ROUNDS; round += 1) {
        for (let i = 0; i < SIZE; i += 1) {
          const other = instances[(i + stride) % SIZE];
          h = (h * 31 + exercise(instances[i], i + round, other)) | 0;
        }
      }
      return h;
    }
    if (PHASE === 'churn') {
      // Keep the last full batch of 16 alive, as `absorb` partners, and drop
      // older batches whole. Batches are replaced, never overwritten in
      // place: on Iron Horse at 458bfc565 an array element created from a
      // `const` binding's value is read-only (see benches/README.md).
      let previous = [];
      let current = [];
      let h = 0;
      for (let i = 0; i < SIZE; i += 1) {
        const o = makers[0](i, i & 255);
        h = (h * 31 + exercise(o, i, previous.length === 16 ? previous[i & 15] : o)) | 0;
        current.push(o);
        if (current.length === 16) {
          previous = current;
          current = [];
        }
      }
      return h;
    }
    throw Error('unknown phase ' + PHASE);
  }
  return VARIANT + ':' + PHASE + ':' + SIZE + ':' + run();
}())
