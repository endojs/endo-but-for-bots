var reply;
const input = new Promise(resolve => { reply = resolve; });
var saved;
var copy = {};
var capture;
var iterator;
var poison;
var values;
var g1;
var g2;
var a1;
var a2;
var total = 0;
function* simple(x) {
    const same = arguments;
    yield same;
    yield [same === arguments, arguments[0]];
}
function* complex(x = 9) {
    const same = arguments;
    yield same;
    yield [same === arguments, arguments[0]];
}
async function first(x) {
    const same = arguments;
    const value = await input;
    return [same === arguments, arguments[0], value];
}
async function second(x = 8) {
    const same = arguments;
    const value = await input;
    return [same === arguments, arguments[0], value];
}
function escape(x) {
    saved = arguments;
    capture = () => arguments;
}
var stripped;
