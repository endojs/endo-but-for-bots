let history = "";
const target = { set x(value) { history += "w" + value; } };
function receiver() { history += "r"; return target; }
const source = { get value() { history += "g"; return undefined; } };
function* suspended() {
  const result = ({ value: receiver().x = yield "pause" } = source);
  if (result !== source) throw 1;
  return "done";
}
const iterator = suspended();
const first = iterator.next();
if (first.done || first.value !== "pause" || history !== "rg") throw 2;
