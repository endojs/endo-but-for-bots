// LibJS's test-js runner supplies __reportTest__ and reads __TestResults__
// after the script; the epilogue does that reading here.
globalThis.__reportTest__ = function () {};
if (typeof globalThis.print !== "function") globalThis.print = function () {};
// test-common.js routes console.log into __UserOutput__; the shell's console
// only has to exist.
if (typeof globalThis.console !== "object") globalThis.console = { log: function () {} };
