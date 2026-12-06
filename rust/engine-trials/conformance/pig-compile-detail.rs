#![forbid(unsafe_code)]

use pigiron::{
    compiler::compile_script_for_profile,
    program_wire::{compile_artifact_for_profile, ScriptProfile},
};
use std::io::{self, Read};

fn main() {
    let mut source = String::new();
    io::stdin().read_to_string(&mut source).unwrap();
    let profile = ScriptProfile::FinalizationRegistry69;
    println!(
        "bytes={} utf16={}",
        source.len(),
        source.encode_utf16().count()
    );
    match compile_script_for_profile(&source, profile) {
        Err(error) => println!("compiler={error:?}"),
        Ok(program) => {
            let ops = program.ops().len()
                + program
                    .functions()
                    .iter()
                    .map(|f| f.ops.len())
                    .sum::<usize>();
            println!("functions={} operations={ops}", program.functions().len());
            match compile_artifact_for_profile(&source, profile) {
                Ok(artifact) => println!("artifact_bytes={}", artifact.bytes().len()),
                Err(error) => println!("artifact={error:?}"),
            }
        }
    }
}
