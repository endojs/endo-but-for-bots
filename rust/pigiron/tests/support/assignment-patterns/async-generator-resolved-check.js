if (history !== "rgwio" || status !== "fulfilled" || assigned !== 7 ||
    !result.done || result.value !== "done") throw 2;
out(new Uint8Array([42]));
