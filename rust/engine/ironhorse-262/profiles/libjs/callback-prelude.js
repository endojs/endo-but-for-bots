// One case per test() callback, as LibJS's runner reports one result per
// callback. The whole script runs, every callback with it; this case reads
// the outcome of the __callbackTarget__-th test() call alone.
var __callbackCalls__ = 0;
var __callbackOutcome__ = null;
var __callbackTest__ = test;
test = function (message, callback) {
  var index = __callbackCalls__++;
  if (index !== __callbackTarget__) return __callbackTest__(message, callback);
  return __callbackTest__(message, function () {
    try {
      var result = callback.apply(this, arguments);
      __callbackOutcome__ = "pass";
      return result;
    } catch (error) {
      __callbackOutcome__ = String(error);
      throw error;
    }
  });
};
