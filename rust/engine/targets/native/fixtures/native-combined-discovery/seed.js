"use strict";
{
  globalThis.sortInput = ["b", "a", "b", "a", "b", "a", "b", "a"];
  globalThis.typedInput = new Uint32Array(8);
  for (let i = 0; i < 8; i += 1) typedInput[i] = 7 - i;
  globalThis.source = new Array(2);
  source[0] = 7;
  if (@COMPACT@) source[1] = 0;
  let owner = source;
  if (@PROTOTYPE@) {
    owner = Object.create(Array.prototype);
    Object.setPrototypeOf(source, owner);
  }
  for (let i = 0; i < @COUNT@; i += 1) owner["m3_ordinary_" + i] = i;
}
