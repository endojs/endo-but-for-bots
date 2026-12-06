"use strict";
{
  const array = sortInput.sort();
  const typed = typedInput.sort();
  const sparse = new Uint8Array(source);
  const out = new Uint8Array(18);
  for (let i = 0; i < 8; i += 1) {
    out[i] = array[i] === "a" ? 1 : array[i] === "b" ? 2 : 255;
    out[i + 8] = typed[i];
  }
  out[16] = sparse[0];
  out[17] = sparse[1];
  if (array !== sortInput || typed !== typedInput || sparse.length !== 2) throw 41;
  emit(out);
}
