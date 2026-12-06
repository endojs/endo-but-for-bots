"""Add equivalent observers and isolated mutants to a disposable probe build."""
from pathlib import Path
import runpy
import sys

packet = Path(sys.argv[1])
variant = sys.argv[2]
assert variant in ("baseline", "candidate")

# Reuse the six actual roster counters and delivery meters. Exclude the
# previous experiment's iterator-only preparation wrapper and mutants.
ready_script = Path("rust/engine/targets/native/evidence/m3/ready-qualification/instrument_vm.py")
code = ready_script.read_text()
begin = code.index('    prep = "    pub(super) fn prepare_typed_array_iterator_intrinsics')
end = code.index('path.write_text(source)', begin)
Path("instrument_ready_counters.py").write_text(code[:begin] + code[end:])
sys.argv = ["instrument_ready_counters.py", "candidate"]
runpy.run_path(sys.argv[0], run_name="__main__")

path = Path("rust/engine/ironhorse-vm/src/interp/property/keys.rs")
source = path.read_text()
selected = ("self.install_pending_intrinsics();" if variant == "baseline"
            else "self.prepare_pending_intrinsic_keys();")
sites = (
    ("resolve_at_key", "                    ", selected,
     "Some(Slot::of(Kind::At, Payload::At(id, 0)))"),
    ("to_read_key", "        ", "self.install_pending_intrinsics();", "Ok(ReadKey::Id(id))"),
    ("to_property_id", "        ", "self.install_pending_intrinsics();", "Ok(id)"),
)
for site, indent, call, result in sites:
    anchor = f"{indent}{call}\n{indent}{result}"
    assert source.count(anchor) == 1, (variant, site)
    replacement = [
        "let probe_key_armed = self.meter.delivery.is_some();",
        "if probe_key_armed {",
        f'    println!("key begin site={site} floor={{}} table={{}} id={{id}}",',
        "        self.installed_names_len, self.symbol_names.len());",
        "}",
    ]
    if site == "resolve_at_key":
        replacement.extend([
            'match std::env::var("IH_COMPUTED_CONTROL").as_deref() {',
            '    Ok("skip") => {}',
            '    Ok("disabled") => self.install_pending_intrinsics(),',
            f"    _ => {call[:-1]},",
            "}",
        ])
    else:
        replacement.append(call)
    replacement.extend([
        "if probe_key_armed {",
        f'    println!("key end site={site} floor={{}} table={{}} id={{id}}",',
        "        self.installed_names_len, self.symbol_names.len());",
        "}",
        result,
    ])
    source = source.replace(anchor, "\n".join(indent + line for line in replacement))
path.write_text(source)

# Keep the original measured entries identical. Extend only their host-side
# schedule, with an independently restored one-short run and exact retry.
probe = (packet / "probe.rs").read_text()
anchor = '''            let receipt = machine.deliver(2, "work", FUEL).unwrap();
            println!("case locked site={site} count={count} phase=recovery");'''
assert probe.count(anchor) == 1
probe = probe.replace(anchor, '''            let funded = machine.deliver(2, "work", FUEL).unwrap();
            println!("case locked site={site} count={count} phase=one-short");
            machine.abort().unwrap();
            let refused = machine.deliver(2, "work", funded.whole - 1).unwrap_err();
            assert!(matches!(refused, Error::Fuel { .. }));
            println!("refusal locked site={site} count={count} details={refused:?}");
            println!("case locked site={site} count={count} phase=exact");
            let receipt = machine.deliver(2, "work", funded.whole).unwrap();
            assert_eq!(receipt.raw, funded.raw);
            assert_eq!(receipt.whole, funded.whole);
            assert_eq!(receipt.remaining, 0);
            println!("case locked site={site} count={count} phase=recovery");''')
probe += '\n#[path = "computed_key_paired_history.rs"]\nmod paired_history;\n'
Path("rust/endo/tests/computed_key_paired.rs").write_text(probe)
Path("rust/endo/tests/computed_key_paired_history.rs").write_text(
    (packet / "paired_history.rs").read_text()
)
