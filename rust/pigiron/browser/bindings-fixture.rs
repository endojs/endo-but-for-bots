macro_rules! child_body {
    () => {
        "let held = 19; globalThis.seen = this; (() => this === globalThis ? ++held : 99);"
    };
}

pub(super) const CHILD: &str = concat!("\r\n", child_body!());

pub(super) const SETUP: &str = "
    'use strict';
    function makeCounter(start) {
        var firstStep = step();
        function step() { return 99; }
        function step() { return count === undefined ? 0 : ++count; }
        var count = start;
        return function Counter() {
            this.value = step() + firstStep;
            this.identity = Counter;
        };
    }
    var Counter = makeCounter(10);
    var proto = Counter.prototype;
    proto.marker = 7;
    var first = new Counter();
    var keyed = {};
    keyed.z = 1;
    keyed[Symbol.species] = 2;
    keyed[10] = 3;
    keyed['Symbol.species'] = 4;
    keyed[2] = 5;
    keyed[Symbol.hasInstance] = 6;
    var sparse = Array(3);
    sparse[1] = 7;
    var child = new Compartment();
    var sibling = new Compartment();
    var settleArrow;
    var signal = new Promise(resolve => { settleArrow = resolve; });
    var sender = {value: 22, start: function (argument) {
        var finish = async () => {
            await signal;
            out(this.value === 22 && arguments[0] === 3 ? 22 : 99);
        };
        finish();
    }};
    sender.start(3);
    out(first.value === 11 && first.identity === Counter &&
        first instanceof Counter &&
        globalThis.Counter === Counter ? 13 : 99);
";

pub(super) const SETTLE: &str = concat!(
    "
    'use strict';
    Counter.prototype = {};
    var second = new Counter();
    out(first.marker === 7 && 'marker' in first &&
        Object.getPrototypeOf(first) === proto && !(first instanceof Counter) &&
        second.value === 12 && second instanceof Counter &&
        second.identity === Counter ? 14 : 99);
    var keys = Reflect.ownKeys(keyed);
    out(keys.length === 6 && keys[0] === '2' && keys[1] === '10' &&
        keys[2] === 'z' && keys[3] === 'Symbol.species' &&
        keys[4] === Symbol.species && keys[5] === Symbol.hasInstance &&
        keyed[keys[3]] === 4 && keyed[keys[4]] === 2 ? 15 : 99);
    var mapped = sparse.map(function (value, index) { return value + index; });
    out(mapped.length === 3 && !(0 in mapped) && 1 in mapped &&
        !(2 in mapped) && mapped.join('|') === '|8|' ? 16 : 99);
    var body = '",
    child_body!(),
    "';
    var exact = '\\r\\n' + body;
    var run = child.evaluate;
    var childCounter = run.call(child, exact);
    var refused = 0;
    try { run.call(sibling, exact); } catch (e) { if (e instanceof SyntaxError) ++refused; }
    try { run.call(child, '\\n' + body); } catch (e) { if (e instanceof SyntaxError) ++refused; }
    out(refused === 2 && child.globalThis.seen === child.globalThis &&
        child.globalThis.Object === Object && !('held' in child.globalThis) &&
        childCounter.call(globalThis) === 20 ? 20 : 99);
    settleArrow(1);
"
);

pub(super) const VERIFY: &str = "
    'use strict';
    var third = new Counter();
    out(third.value === 13 && third.identity === Counter &&
        second.value === 12 && first.value === 11 &&
        first.constructor === Counter && mapped.join('|') === '|8|' &&
        keys[4] === Symbol.species ? 17 : 99);
    out(childCounter() === 21 && sibling.globalThis.seen === undefined ? 21 : 99);
";
