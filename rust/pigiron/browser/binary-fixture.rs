pub(super) const SETUP: &str = "
    let buffer = new ArrayBuffer(8193);
    let left = new Uint8Array(buffer, 4095, 3);
    let right = new Uint8Array(buffer, 4096);
    let separate = new Uint8Array(new ArrayBuffer(8193), 4095, 3);
    left[0] = 16;
    left[1] = 32;
    let copy = new Uint8Array(left);
    out(left.buffer === buffer && right.buffer === buffer &&
        right.byteOffset === 4096 && right.byteLength === 4097 &&
        buffer.byteLength === 8193 && right[4096] === 0 ? 41 : 99);
";

pub(super) const SETTLE: &str = "
    let unchanged = right[0] === 32 && left[2] === 0;
    right[0] = 258;
    left[2] = 48;
    out(unchanged && left[1] === 2 && right[1] === 48 && copy[1] === 32 &&
        copy.buffer !== buffer && separate[0] === 0 ? 42 : 99);
";

pub(super) const VERIFY: &str = "
    let tail = new Uint8Array(buffer, 4096, 2);
    left[0] = 0;
    out(tail[0] === 2 && tail[1] === 48 && tail.buffer === left.buffer &&
        copy[0] === 16 && separate.buffer !== buffer ? 43 : 99);
";
