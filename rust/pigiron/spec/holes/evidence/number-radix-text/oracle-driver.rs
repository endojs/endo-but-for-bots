#![forbid(unsafe_code)]
use std::io::{BufRead, BufWriter, Write, stdin, stdout};
use pigiron_number_radix_text::number_radix_text;
fn main() -> std::io::Result<()> {
    let mut out = BufWriter::new(stdout().lock());
    for line in stdin().lock().lines() {
        let line = line?;
        let (bits, radix) = line.split_once(' ').unwrap();
        let bits = u64::from_str_radix(bits, 16).unwrap();
        let radix = radix.parse().unwrap();
        writeln!(out, "{}", number_radix_text(bits, radix).as_deref().unwrap_or("NONE"))?;
    }
    Ok(())
}
