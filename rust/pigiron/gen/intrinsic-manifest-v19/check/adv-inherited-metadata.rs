#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v18 as previous;
use pigiron_intrinsic_manifest_v19 as manifest;

const ASSERTION: &str = "specgraph assertion";

fn require(condition: bool) -> Result<(), &'static str> {
    condition.then_some(()).ok_or(ASSERTION)
}

// check: INTRINSIC-STRING-SHAPE-1
#[test]
fn inherited_symbol_names_use_exact_registry_spelling() -> Result<(), &'static str> {
    for &symbol in previous::symbols() {
        let name = symbol.name();
        require(manifest::symbol(name) == Some(symbol))?;
        for query in [
            name.to_ascii_uppercase(),
            name.to_ascii_lowercase(),
            format!("@@{name}"),
            format!("[@@{name}]"),
            format!("Symbol.{name}"),
            format!("[Symbol.{name}]"),
            format!("\t{name}"),
            format!("{name}\u{feff}"),
            format!("{name}\0more"),
        ] {
            require(manifest::symbol(&query) == previous::symbol(&query))?;
        }
    }
    Ok(())
}
