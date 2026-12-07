//! Conservative compatibility identity for the native delivery profile.
//! A charging-point edit can change a receipt without changing any weight.
#![forbid(unsafe_code)]

#[cfg(feature = "ironhorse-engine")]
#[allow(dead_code)]
#[path = "../engine/ironhorse-meter/src/sha256.rs"]
mod sha256;

#[cfg(feature = "ironhorse-engine")]
fn schedule() -> std::io::Result<()> {
    use std::fs;
    use std::path::Path;
    fn bind(hash: &mut sha256::Sha256, path: &Path) -> std::io::Result<()> {
        if path.is_dir() {
            let mut entries = fs::read_dir(path)?
                .map(|entry| entry.map(|e| e.path()))
                .collect::<Result<Vec<_>, _>>()?;
            entries.sort();
            for entry in entries {
                bind(hash, &entry)?;
            }
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            let name = path.to_str().expect("Rust source path").replace('\\', "/");
            let contents = fs::read(path)?;
            for part in [name.as_bytes(), &contents] {
                hash.update(&(part.len() as u64).to_be_bytes());
                hash.update(part);
            }
        }
        Ok(())
    }

    let mut hash = sha256::Sha256::new();
    for root in [
        "../engine/ironhorse-meter/src",
        "../engine/ironhorse-regexp/src",
        "../engine/ironhorse-vm/src",
        "src/ironhorse_delivery.rs",
    ] {
        println!("cargo:rerun-if-changed={root}");
        bind(&mut hash, Path::new(root))?;
    }
    println!(
        "cargo:rustc-env=IH_M3_SCHEDULE={}",
        sha256::hex(&hash.finalize())
    );
    Ok(())
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(feature = "ironhorse-engine")]
    schedule().expect("fingerprint native execution schedule");
}
