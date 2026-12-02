Write Rust under `gen/<unit>/src/`, beginning `src/lib.rs` with
`#![forbid(unsafe_code)]`. Implement only the reviewed public contract.
Place `// req: ID, ID` immediately above the item or statement that realizes each
requirement. A requirement without code of its own uses `// req-none: ID — reason`
in `src/lib.rs`. The coordinator supplies Cargo and compiler metadata. Use declared Rust dependencies
only through the reviewed contracts of their named crates.
Run `check <unit> --no-tests` for the implementation build once that metadata is
available. Its constraint report can include outstanding checks that the coordinator will
merge later.
For direct Cargo diagnostics set `CARGO_TARGET_DIR` to your private scratch directory
outside `gen/`.
