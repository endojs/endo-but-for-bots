(function () {
  var failures = [];
  var count = 0;
  for (var suite in __TestResults__) {
    for (var name in __TestResults__[suite]) {
      count++;
      var result = __TestResults__[suite][name];
      if (result.result !== "pass") {
        failures.push(suite + " > " + name + ": " + result.details);
      }
    }
  }
  if (count === 0) throw new Error("no LibJS test ran");
  if (failures.length > 0) throw new Error(failures.join("\n"));
})();
