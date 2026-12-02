pub(super) const SETUP: &str = "
    let fulfillLeft, fulfillRight, rejectLeft, rejectRight;
    const left = new Promise(resolve => { fulfillLeft = resolve; });
    const right = new Promise(resolve => { fulfillRight = resolve; });
    const badLeft = new Promise((resolve, reject) => { rejectLeft = reject; });
    const badRight = new Promise((resolve, reject) => { rejectRight = reject; });
    let bypassCalls = 0, leftGets = 0, rightGets = 0, complete = 0;
    const operands = {
        get left() { leftGets++; out(201); return left; },
        get right() { rightGets++; out(202); return right; },
        get abrupt() { out(203); throw 7; },
        method() { return this; }
    };
    const key = { toString() { out(204); return 'result'; } };
    async function leftRun() {
        try {
            const result = { [key]: await operands.left ?? 22 };
            out(result.result === 22 ? 211 : 99);
            complete++;
        } finally { out(212); }
    }
    async function rightRun() {
        try {
            const result = { [key]: null ?? await operands.right };
            out(result.result === 23 ? 213 : 99);
            complete++;
        } finally { out(214); }
    }
    async function leftReject() {
        try { out(await badLeft ?? missingLeftFallback); }
        catch (reason) { out(reason === 24 ? 215 : 99); complete++; }
        finally { out(216); }
    }
    async function rightReject() {
        try { out(undefined ?? await badRight); }
        catch (reason) { out(reason === 25 ? 217 : 99); complete++; }
        finally { out(218); }
    }
    function skipped() { bypassCalls++; return right; }
    async function bypass() {
        out((false ?? await skipped()) === false ? 205 : 99);
        out((operands.method ?? missingMethod)() === undefined ? 206 : 99);
        out((null ?? operands.method)() === undefined ? 207 : 99);
        try { operands.abrupt ?? skipped(); }
        catch (reason) { out(reason === 7 ? 208 : 99); }
    }
    leftRun();
    rightRun();
    leftReject();
    rightReject();
    bypass();
    left.then(async (value) => out((await value ?? 26) === 26 ? 219 : 99));
    out(209);
";

pub(super) const SETTLE: &str = "
    out(210);
    fulfillLeft(null);
    fulfillRight(23);
    rejectLeft(24);
    rejectRight(25);
";

pub(super) const VERIFY: &str = "
    out(bypassCalls === 0 && leftGets === 1 && rightGets === 1
        && complete === 4 ? 220 : 99);
";
