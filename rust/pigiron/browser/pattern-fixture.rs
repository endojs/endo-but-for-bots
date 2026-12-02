pub(super) const SETUP: &str = r#"
    let cases = [];
    function record(value, id, close, done) {
        let steps = 0;
        let iterator = {
            return: function () {
                out(close);
                if (id >= 40) throw 99;
                return {};
            }
        };
        Object.defineProperty(iterator, "next", {
            configurable: true,
            get: function () {
                out(id + 1);
                return function () {
                    if (this !== iterator) throw 98;
                    steps++;
                    out(id + 1 + steps);
                    return {done: done, value: steps === 1 ? value : 6};
                };
            }
        });
        iterator[Symbol.iterator] = function () { return this; };
        return iterator;
    }
    function start(id, done, reject) {
        let resolve, fail, retained, retainedLater;
        let gate = new Promise(function (a, b) { resolve = a; fail = b; });
        let reason = {};
        let inner = record(undefined, id, id + 4, done);
        let parent = record(inner, id + 5, id + 9, false);
        let outer = record({picked: parent, b: 3}, id + 10, id + 14, false);
        function keep(read, readLater) {
            retained = read;
            retainedLater = readLater;
            return gate;
        }
        function inTdz(read) {
            try { read(); return false; }
            catch (e) { return e instanceof ReferenceError; }
        }
        async function run([answer = 7], getAnswer = () => answer) {
            var answer = 9;
            try {
                for (const {picked: [[x = await keep(() => x, () => y), y]], ...rest} of outer) {
                    out(retained() === x && retainedLater() === y && x === 7 && y === (done ? undefined : 6)
                        && rest.b === 3 && !("picked" in rest) && getAnswer() === 7 && answer === 9 ? id + 15 : 99);
                    break;
                }
            } catch (e) {
                out(e === reason && getAnswer() === 7 && answer === 9 ? id + 16 : 99);
            }
        }
        run([]);
        cases[cases.length] = {
            settle: function () {
                if (!inTdz(retained) || !inTdz(retainedLater)) out(99);
                Object.defineProperty(inner, "next", {value: function () { throw 97; }});
                if (reject) fail(reason);
                else resolve(7);
            },
            check: function () {
                let good = reject ? inTdz(retained) && inTdz(retainedLater)
                    : retained() === 7 && retainedLater() === (done ? undefined : 6);
                out(good ? id + 17 : 99);
            }
        };
    }
    start(10, false, false);
    start(20, true, false);
    start(40, false, true);
    start(60, true, true);
"#;

pub(super) const SETTLE: &str = "
    out(90);
    cases[0].settle();
    cases[1].settle();
    cases[2].settle();
    cases[3].settle();
";

pub(super) const VERIFY: &str = "
    cases[0].check();
    cases[1].check();
    cases[2].check();
    cases[3].check();
";
