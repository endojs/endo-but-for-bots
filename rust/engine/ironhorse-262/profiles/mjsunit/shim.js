// V8's d8 shell supplies print; mjsunit.js uses it only for warnings.
if (typeof globalThis.print !== "function") globalThis.print = function () {};
