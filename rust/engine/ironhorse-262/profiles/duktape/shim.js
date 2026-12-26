// Duktape's test runner: print writes its arguments, space-separated, and a
// newline; the expected stdout is the script's /*=== ... ===*/ blocks.
var __profileOutput__ = [];
globalThis.print = function () {
  __profileOutput__.push(Array.prototype.map.call(arguments, String).join(" ") + "\n");
};
