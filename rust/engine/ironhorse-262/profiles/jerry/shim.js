// JerryScript's native assert accepts exactly one boolean true.
function assert(value) {
  if (value !== true) {
    throw new Error("assert failed: " + value);
  }
}
