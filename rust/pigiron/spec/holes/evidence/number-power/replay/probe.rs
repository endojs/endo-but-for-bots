#![forbid(unsafe_code)]
use pigiron_number_power::exponentiate;
const CASES: &[u8] = include_bytes!("cases.bin");
fn main() {
    let mut mismatches = 0u32;
    let mut first = None;
    for (index, row) in CASES.chunks_exact(24).enumerate() {
        let read = |n: usize| u64::from_be_bytes(row[n..n + 8].try_into().unwrap());
        if exponentiate(read(0), read(8)) != read(16) {
            mismatches += 1;
            first.get_or_insert(index);
        }
    }
    println!("{{\"count\":{},\"mismatches\":{},\"first\":{}}}",CASES.len()/24,mismatches,first.map_or_else(|| "null".into(), |n| n.to_string()));
}
