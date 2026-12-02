pub(super) const SETUP: &str = "
    var map = new Map();
    var key = {};
    var exhausted = map.keys();
    var finished = exhausted.next().done;
    map.set(key, 1);
    map.set('changed', 2);
    var active = map.entries();
    var alias = active;
    var other = map.keys();
    var savedNext = Object.getPrototypeOf(active).next;
    var first = active.next();
    var wake;
    var waiting = new Promise(function(resolve) { wake = resolve; });
    var resumed = 0;
    async function track() {
        for (const item of map.keys()) {
            var both = await Promise.all([waiting, Promise.resolve(2)]);
            resumed = item === key ? both[0] + both[1] : -1;
            break;
        }
    }
    track();
    out(finished && first.value[0] === key && first.value[1] === 1 ? 51 : 99);
";

pub(super) const SETTLE: &str = "
    map.set('changed', 3);
    var second = savedNext.call(alias).value;
    out(active === alias && second[0] === 'changed' && second[1] === 3 ? 52 : 99);
    map.clear();
    map.set(key, 4);
    var visited = 0;
    map.forEach(function(value, entryKey) {
        visited += value;
        if (entryKey === key) map.set('last', 5);
    });
    var reinserted = active.next().value;
    out(visited === 9 && reinserted[0] === key && reinserted[1] === 4 &&
        other.next().value === key && exhausted.next().done ? 53 : 99);
    wake(3);
";

pub(super) const VERIFY: &str = "
    var last = savedNext.call(alias).value;
    var done = active.next().done;
    map.set('new', 6);
    out(resumed === 5 && last[0] === 'last' && last[1] === 5 && done && alias.next().done &&
        other.next().value === 'last' && other.next().value === 'new' &&
        exhausted.next().done && Map.prototype.entries === Map.prototype[Symbol.iterator] ? 54 : 99);
";
