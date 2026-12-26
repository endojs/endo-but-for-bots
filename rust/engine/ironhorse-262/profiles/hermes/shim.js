// Hermes' print (lib/VM/JSLib/print.cpp): each argument's ToString,
// space-delimited, then a newline. The expected output is the script's
// FileCheck directives.
var __profileOutput__ = [];
globalThis.print = function () {
  __profileOutput__.push(Array.prototype.map.call(arguments, String).join(" ") + "\n");
};
