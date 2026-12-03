let history = "";
let release;
let reject;
let assigned;
let status;
let result;
const marker = {};
const gate = new Promise(function (resolve, rejectGate) {
  release = resolve;
  reject = rejectGate;
});
const target = { set x(value) { assigned = value; history += "w"; } };
function receiver() { history += "r"; return target; }
const source = { get value() { history += "g"; return undefined; } };
const inner = {
  [Symbol.iterator]() { return this; },
  next() { return { done: false, value: source }; },
  return() { history += "i"; return {}; },
};
const outer = {
  [Symbol.iterator]() { return this; },
  next() { return { done: false, value: inner }; },
  return() { history += "o"; return {}; },
};
async function* run() {
  for ([{ value: receiver().x = await gate }] of outer) { break; }
  return "done";
}
const pending = run().next();
pending.then(function (value) { status = "fulfilled"; result = value; },
             function (error) { status = "rejected"; result = error; });
if (history !== "rg" || status !== undefined || assigned !== undefined) throw 1;
