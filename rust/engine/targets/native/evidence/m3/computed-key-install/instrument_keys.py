from pathlib import Path
import sys

control = sys.argv[1] == "skip"

path = Path("rust/engine/ironhorse-vm/src/interp/property/keys.rs")
source = path.read_text()
sites = {
    "resolve_at_key": ("                    self.install_pending_intrinsics();",
                    "                    Some(Slot::of(Kind::At, Payload::At(id, 0)))"),
    "to_read_key": ("        self.install_pending_intrinsics();", "        Ok(ReadKey::Id(id))"),
    "to_property_id": ("        self.install_pending_intrinsics();", "        Ok(id)"),
}
for site, (call, end) in sites.items():
    old = "\n".join((call, end))
    assert source.count(old) == 1, site
    spaces = call[:len(call)-len(call.lstrip())]
    print_site = (
        f'{spaces}if self.meter.delivery.is_some() {{\n'
        f'{spaces}    println!("key site={site} armed=true id={{id}}");\n'
        f'{spaces}}}'
    )
    action = end if control else old
    source = source.replace(old, "\n".join((print_site, action)))
path.write_text(source)
