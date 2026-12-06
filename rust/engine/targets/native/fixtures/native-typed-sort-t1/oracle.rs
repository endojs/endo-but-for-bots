// Independent expectations for the typed-array sort integration test.
// This module only models ordinary dense typed-array inputs.

pub const RAW_PER_ACTION: u64 = 16_384;
pub const DIFFERENTIAL_LENGTHS: [usize; 4] = [0, 1, 8, 16];
// (length, ascending raw insertion charge, descending raw insertion charge)
pub const U32_RECEIPT_CASES: [(usize, u64, u64); 4] = [
    (0, 0, 0),
    (1, 32_768, 32_768),
    (8, 491_520, 1_294_336),
    (16, 1_015_808, 4_702_208),
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Actions {
    pub collected: u64,
    pub comparisons: u64,
    pub shifts: u64,
    pub final_placements: u64,
    pub output: u64,
}

impl Actions {
    pub fn raw(self) -> u64 {
        (self.collected + self.comparisons + self.shifts + self.final_placements + self.output)
            * RAW_PER_ACTION
    }
}

// Count inversions directly from the original input. An item shifts once for
// each earlier greater item, and has one extra comparison exactly when at
// least one earlier item can stop it. Equal items never shift past one another.
pub fn paid_actions<T>(input: &[T], greater: impl Fn(&T, &T) -> bool) -> Actions {
    let mut comparisons = 0;
    let mut shifts = 0;
    for (index, item) in input.iter().enumerate().skip(1) {
        let inversions = input[..index]
            .iter()
            .filter(|earlier| greater(earlier, item))
            .count();
        shifts += inversions as u64;
        comparisons += (inversions + usize::from(inversions < index)) as u64;
    }
    Actions {
        collected: input.len() as u64,
        comparisons,
        shifts,
        final_placements: input.len().saturating_sub(1) as u64,
        output: input.len() as u64,
    }
}

pub fn ascending(n: usize) -> Vec<u32> {
    (0..u32::try_from(n).unwrap()).collect()
}

pub fn descending(n: usize) -> Vec<u32> {
    ascending(n).into_iter().rev().collect()
}

// Equal-shape receipt difference, descending minus ascending. All charges
// except comparisons and shifts cancel. No subtraction for empty/singleton.
pub fn descending_minus_ascending_raw(n: usize) -> u64 {
    let n = n as u64;
    n.saturating_sub(1).pow(2) * RAW_PER_ACTION
}

pub fn le_u32(values: &[u32]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

pub fn le_u64(values: &[u64]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

pub fn le_i64(values: &[i64]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

// These lists are authored independently of paid_actions.
pub const U32_INPUT: [u32; 7] = [10, u32::MAX, 2, 0, 10, 2, 1 << 31];
pub const U32_SORTED: [u32; 7] = [0, 2, 2, 10, 10, 1 << 31, u32::MAX];

const NEG_ZERO: u64 = 0x8000_0000_0000_0000;
const POS_ZERO: u64 = 0;
const NEG_INF: u64 = 0xfff0_0000_0000_0000;
const POS_INF: u64 = 0x7ff0_0000_0000_0000;
const NEG_TWO: u64 = 0xc000_0000_0000_0000;
const POS_TEN: u64 = 0x4024_0000_0000_0000;
const NAN_PAYLOAD: u64 = 0x7ff8_0000_0000_0123;
const NEG_NAN_PAYLOAD: u64 = 0xfff8_0000_0000_0042;
const CANONICAL_NAN: u64 = 0x7ff8_0000_0000_0000;

pub const F64_INPUT: [u64; 9] = [
    NAN_PAYLOAD,
    POS_ZERO,
    POS_TEN,
    NEG_ZERO,
    NEG_INF,
    NEG_NAN_PAYLOAD,
    POS_INF,
    NEG_TWO,
    NEG_ZERO,
];
pub const F64_SORTED: [u64; 9] = [
    NEG_INF,
    NEG_TWO,
    NEG_ZERO,
    NEG_ZERO,
    POS_ZERO,
    POS_TEN,
    POS_INF,
    CANONICAL_NAN,
    CANONICAL_NAN,
];

pub fn greater_f64_bits(left: &u64, right: &u64) -> bool {
    let left = f64::from_bits(*left);
    let right = f64::from_bits(*right);
    if right.is_nan() {
        return false;
    }
    left.is_nan()
        || left > right
        || (left == 0.0 && right == 0.0 && left.is_sign_positive() && right.is_sign_negative())
}

pub const I64_INPUT: [i64; 8] = [
    (1 << 53) + 1,
    i64::MAX,
    0,
    -(1 << 53),
    i64::MIN,
    1 << 53,
    -((1 << 53) + 1),
    0,
];
pub const I64_SORTED: [i64; 8] = [
    i64::MIN,
    -((1 << 53) + 1),
    -(1 << 53),
    0,
    0,
    1 << 53,
    (1 << 53) + 1,
    i64::MAX,
];
pub const U64_INPUT: [u64; 7] = [u64::MAX, (1 << 53) + 1, 0, 1 << 63, 1 << 53, 2, 0];
pub const U64_SORTED: [u64; 7] = [0, 0, 2, 1 << 53, (1 << 53) + 1, 1 << 63, u64::MAX];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Method {
    Sort,
    ToSorted,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Comparator {
    Omitted,
    Undefined,
}

pub const ARMS: [(Method, Comparator); 4] = [
    (Method::Sort, Comparator::Omitted),
    (Method::Sort, Comparator::Undefined),
    (Method::ToSorted, Comparator::Omitted),
    (Method::ToSorted, Comparator::Undefined),
];

pub struct Expected {
    pub result_bytes: Vec<u8>,
    pub source_bytes: Vec<u8>,
    pub same_object: bool,
}

pub fn expected(method: Method, input: Vec<u8>, sorted: Vec<u8>) -> Expected {
    let same_object = method == Method::Sort;
    Expected {
        source_bytes: if same_object { sorted.clone() } else { input },
        result_bytes: sorted,
        same_object,
    }
}

// Receipt harness:
// - Stage input through two different histories, publish to each store, and
//   deliver the same script with identical operation and input to both stores.
// - For each length, compare ascending and descending receipts in the same
//   store, operation, and comparator arm. The expected descending-minus-
//   ascending delta is descending_minus_ascending_raw(n).
// - For each baseline delivery with receipt R, deliver from the same initial
//   published state under R.raw and verify identical outputs and raw receipt.
//   Deliver from that state at R.raw - 1, verify failure, and retry at R.raw
//   from a fresh equivalent state. Check receipt and bytes/identity again.
// - For a callable comparator, compare tuned and baseline compile modes using
//   the same script and initial state. This oracle makes no insertion charge
//   assumptions for that arm.
