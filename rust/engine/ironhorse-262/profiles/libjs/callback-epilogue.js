if (__callbackOutcome__ === null) {
  throw new Error("test() call " + __callbackTarget__ + " did not run its callback");
}
if (__callbackOutcome__ !== "pass") throw new Error(__callbackOutcome__);
