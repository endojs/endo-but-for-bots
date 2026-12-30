// JavaScriptCore's jsc shell supplies print; the stress scripts define their
// own shouldBe helpers.
if (typeof globalThis.print !== "function") globalThis.print = function () {};
// jsc.cpp installs testLoopCount as a non-enumerable global; under
// run-jsc-stress-tests' NoJIT mode its value is 100.
Object.defineProperty(globalThis, "testLoopCount", {
  value: 100,
  writable: true,
  configurable: true,
});
