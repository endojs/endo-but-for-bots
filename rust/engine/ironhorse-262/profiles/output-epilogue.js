// The epilogue of every "output" profile: compare what the script printed
// (__profileOutput__, filled by the profile's shim) with what its suite
// expects (__profileExpected__, written by profiles.py build). An exact
// baseline must match byte for byte; FileCheck directives follow FileCheck's
// CHECK, CHECK-NEXT and CHECK-LABEL rules for plain-text patterns, without
// --strict-whitespace.
(function () {
  var output = __profileOutput__.join("");
  var expected = __profileExpected__;
  if (typeof expected.exact === "string") {
    if (output !== expected.exact) {
      throw new Error(
        "output differs from the baseline\n--- expected\n" + expected.exact + "--- actual\n" + output
      );
    }
    return;
  }
  var lines = output.split("\n");
  // FileCheck canonicalizes horizontal whitespace unless --strict-whitespace:
  // any run of spaces and tabs matches any other.
  var canonical = function (text) {
    return text.replace(/[ \t]+/g, " ");
  };
  var matches = function (line, pattern) {
    line = canonical(line);
    pattern = canonical(pattern);
    return expected.fullLines ? line.trim() === pattern.trim() : line.indexOf(pattern) !== -1;
  };
  var at = -1;
  for (var i = 0; i < expected.checks.length; i++) {
    var kind = expected.checks[i][0];
    var pattern = expected.checks[i][1];
    if (kind === "CHECK-NEXT") {
      if (!(at + 1 < lines.length && matches(lines[at + 1], pattern))) {
        throw new Error("CHECK-NEXT: " + pattern + "\nnext line: " + lines[at + 1]);
      }
      at += 1;
      continue;
    }
    var found = -1;
    for (var line = at + 1; line < lines.length; line++) {
      if (matches(lines[line], pattern)) {
        found = line;
        break;
      }
    }
    if (found === -1) throw new Error(kind + ": " + pattern + "\nnot found after line " + (at + 1));
    at = found;
  }
})();
