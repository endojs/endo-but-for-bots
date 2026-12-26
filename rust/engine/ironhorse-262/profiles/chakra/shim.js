// ChakraCore's ch shell: WScript.Echo prints its arguments, space-separated,
// and a newline. The baseline is the script's whole stdout.
var __profileOutput__ = [];
var WScript = {
  Echo: function () {
    __profileOutput__.push(Array.prototype.map.call(arguments, String).join(" ") + "\n");
  },
};
globalThis.print = WScript.Echo;
