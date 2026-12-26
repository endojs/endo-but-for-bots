// The SpiderMonkey shell's shell.js reports a failed reportCompare through
// print and keeps going; the epilogue turns any reported failure into a throw.
var __profileFailures__ = [];
globalThis.print = function () {
  var line = Array.prototype.join.call(arguments, " ");
  if (/TEST-UNEXPECTED-FAIL|FAILED!/.test(line)) __profileFailures__.push(line);
};
// shell.js tunes the SpiderMonkey shell's collector; nothing here has one.
globalThis.gcparam = function () {};
