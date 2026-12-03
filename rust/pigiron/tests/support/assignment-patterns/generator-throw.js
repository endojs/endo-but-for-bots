if (history !== "rg") throw 3;
const marker = {};
let reason;
try { iterator.throw(marker); } catch (error) { reason = error; }
if (reason !== marker || history !== "rg" || !iterator.next().done) throw 4;
