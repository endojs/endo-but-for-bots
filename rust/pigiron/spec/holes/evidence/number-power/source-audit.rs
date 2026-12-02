#![forbid(unsafe_code)]

const SOURCE: &str = include_str!("../src/lib.rs");

// check: NUMBER-POWER-BOUNDS-1
#[test]
fn witness_q06() -> Result<(), &'static str> {
    if !SOURCE.contains("ONE => return x,") {
        return Err("specgraph assertion");
    }
    Ok(())
}

// check: NUMBER-POWER-FINITE-1
#[test]
fn witness_q16() -> Result<(), &'static str> {
    if !SOURCE.contains("product_low + OVT > z - product_high") {
        return Err("specgraph assertion");
    }
    Ok(())
}

// check: NUMBER-POWER-FINITE-1
#[test]
fn witness_q17() -> Result<(), &'static str> {
    if !SOURCE.contains("product_low <= z - product_high") {
        return Err("specgraph assertion");
    }
    Ok(())
}

// check: NUMBER-POWER-FINITE-1
#[test]
fn witness_q26() -> Result<(), &'static str> {
    if !SOURCE.contains("let t_h = high_part(3.0 + s2 + r);") {
        return Err("specgraph assertion");
    }
    Ok(())
}

// check: NUMBER-POWER-FINITE-1
#[test]
fn witness_q27() -> Result<(), &'static str> {
    if !SOURCE.contains("let log_high = high_part(((z_h + z_l) + dp_h) + t);") {
        return Err("specgraph assertion");
    }
    Ok(())
}

// check: NUMBER-POWER-FINITE-1
#[test]
fn witness_q35() -> Result<(), &'static str> {
    if !SOURCE.contains("if exponent <= -54 {") {
        return Err("specgraph assertion");
    }
    Ok(())
}

// check: NUMBER-POWER-FINITE-1
#[test]
fn witness_q45() -> Result<(), &'static str> {
    if !SOURCE.contains("const L5: f64 = f64::from_bits(0x3fcd_864a_93c9_db65);") {
        return Err("specgraph assertion");
    }
    Ok(())
}

// check: NUMBER-POWER-FINITE-1
#[test]
fn witness_q53() -> Result<(), &'static str> {
    if !SOURCE.contains("const LG2: f64 = f64::from_bits(0x3fe6_2e42_fefa_39ef);") {
        return Err("specgraph assertion");
    }
    Ok(())
}
