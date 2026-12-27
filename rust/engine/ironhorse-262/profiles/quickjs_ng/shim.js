// The two script-form QuickJS-NG tests define their own assert; the module
// tests (test_bigint.js, test_string_exports.js) are not adapted yet.
if (typeof globalThis.print !== "function") globalThis.print = function () {};
