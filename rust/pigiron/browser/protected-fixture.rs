pub(super) const SETUP: &str = "
    let release;
    let reject;
    let returned = {};
    let thrown = {};
    let completed = 0;
    let first = new Promise(function (resolve) { release = resolve; });
    let second = new Promise(function (resolve, fail) { reject = fail; });
    async function returning() {
        try { return returned; }
        finally {
            out(1);
            let value = await first;
            out(value);
            completed = completed + 1;
        }
    }
    async function throwing() {
        try { throw thrown; }
        finally {
            out(2);
            try { await second; } catch (reason) { out(reason); }
            completed = completed + 1;
        }
    }
    let returnedResult = returning();
    returnedResult.then(function (value) { out(value === returned ? 5 : 99); }, out);
    let thrownResult = throwing();
    thrownResult.then(function () { out(99); }, function (reason) {
        out(reason === thrown ? 6 : 99);
    });
    out(3);
";

pub(super) const SETTLE: &str = "release(4); reject(7); out(9);";
pub(super) const VERIFY: &str = "
    release(99);
    reject(99);
    out(completed === 2 ? 10 : 99);
    returnedResult.then(function (value) { out(value === returned ? 11 : 99); }, out);
    thrownResult.then(function () { out(99); }, function (reason) {
        out(reason === thrown ? 12 : 99);
    });
";
