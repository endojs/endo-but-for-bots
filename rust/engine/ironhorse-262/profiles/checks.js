// The checks of a generated profile case (profiles/README.md § Generated
// profiles). Each failing check is recorded, and the epilogue throws once,
// after every check ran, naming each failure.
var __failures__ = [];
function __show__(value) {
  try {
    if (typeof value === "string") return JSON.stringify(value);
    if (Object.is(value, -0)) return "-0";
    return String(value);
  } catch (error) {
    return "(unprintable)";
  }
}
function __fail__(id, message) {
  __failures__.push(id + ": " + message);
}
function __same__(id, actual, expected) {
  if (!Object.is(actual, expected)) {
    __fail__(id, "expected " + __show__(expected) + ", got " + __show__(actual));
  }
}
function __check__(id, thunk, expected) {
  var actual;
  try {
    actual = thunk();
  } catch (error) {
    __fail__(id, "threw " + __show__(error));
    return;
  }
  __same__(id, actual, expected);
}
function __equal__(id, thunk, expected) {
  var actual;
  try {
    actual = thunk();
  } catch (error) {
    __fail__(id, "threw " + __show__(error));
    return;
  }
  if (!(actual === expected || (actual !== actual && expected !== expected))) {
    __fail__(id, "expected " + __show__(expected) + ", got " + __show__(actual));
  }
}
function __accepts__(id, thunk) {
  try {
    thunk();
  } catch (error) {
    if (error instanceof SyntaxError) __fail__(id, "rejected: " + __show__(error));
  }
}
function __throws__(id, constructor, thunk) {
  try {
    thunk();
  } catch (error) {
    if (!(error instanceof constructor)) {
      __fail__(id, "threw " + __show__(error) + ", expected a " + constructor.name);
    }
    return;
  }
  __fail__(id, "completed, expected a " + constructor.name);
}
function __double__(high, low) {
  var view = new DataView(new ArrayBuffer(8));
  view.setUint32(0, high);
  view.setUint32(4, low);
  return view.getFloat64(0);
}
