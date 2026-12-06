globalThis.result = 0;
const pending = new Promise(resolve => {
  globalThis.resume = resolve;
});
(async () => {
  globalThis.result = await pending;
})();
