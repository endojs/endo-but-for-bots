"use strict";

const makeSiblings = (initial) => {
  let cell = initial;
  const bump = () => {
    cell = cell + 1;
    return cell;
  };
  const read = () => globalThis.restartHome + cell;
  return { bump, read };
};

globalThis.restartHome = 40;
globalThis.restartFirst = makeSiblings(7);
globalThis.restartAlias = globalThis.restartFirst.bump;
globalThis.restartSecond = makeSiblings(7);
