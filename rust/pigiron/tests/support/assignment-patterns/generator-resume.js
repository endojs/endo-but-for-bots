if (history !== "rg") throw 3;
const last = iterator.next(7);
if (!last.done || last.value !== "done" || history !== "rgw7") throw 4;
