// @ts-check
var reply;
const savedJSON = JSON;
const savedParse = JSON.parse;
const savedStringify = JSON.stringify;
const savedBeforeWait = savedParse('{"tail":"\\ud800"}');
let trace = '';
let passed = false;
let result;
const gate = new Promise(resolve => {
  reply = resolve;
});
async function resume() {
  const supplied = await gate;
  const parsed = savedParse('{"a":1,"tail":"\\ud800"}', function (key, value) {
    trace += 'v' + key + ';';
    if (key === 'a') {
      emit(new Uint8Array([supplied]));
      return supplied;
    }
    return value;
  });
  const source = {
    toJSON(key) {
      trace += 'j' + key + ';';
      return {
        get a() {
          trace += 'get;';
          return parsed.a;
        },
        tail: parsed.tail,
      };
    },
  };
  result = savedStringify(source, function (key, value) {
    trace += 'r' + key + ';';
    return value;
  });
  passed =
    supplied === 42 &&
    savedJSON === JSON &&
    savedParse === savedJSON.parse &&
    savedStringify === savedJSON.stringify &&
    savedBeforeWait.tail === parsed.tail &&
    parsed.tail.charCodeAt(0) === 0xd800 &&
    result === '{"a":42,"tail":"\\ud800"}' &&
    trace === 'va;vtail;v;j;r;get;ra;rtail;';
  if (!passed) throw 1;
}
resume();
