"""Count actual name Clone/Hash calls and explicitly labeled relink stages."""
from pathlib import Path
import os
import runpy
import sys

variant = sys.argv[1]


def once(text, old, new):
    assert text.count(old) == 1, old
    return text.replace(old, new)


if not os.environ.get("IH_RELINK_UNOBSERVED"):
    ready = Path("rust/engine/targets/native/evidence/m3/ready-qualification/instrument_vm.py").read_text()
    begin = ready.index('    prep = "    pub(super) fn prepare_typed_array_iterator_intrinsics')
    end = ready.index('path.write_text(source)', begin)
    Path("roster.py").write_text(ready[:begin] + ready[end:])
    sys.argv = ["roster.py", "candidate"]
    runpy.run_path(sys.argv[0], run_name="__main__")

    path = Path("rust/engine/ironhorse-text/src/lib.rs")
    text = path.read_text()
    text = once(text, "#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]",
                 "#[derive(Debug, Default, PartialEq, Eq, PartialOrd, Ord)]")
    anchor = "pub struct SymbolName(Vec<u8>);"
    text = once(text, anchor, anchor + """

    thread_local! {
        static RELINK_NAME_TRACE: std::cell::Cell<Option<[usize; 4]>> = const { std::cell::Cell::new(None) };
    }
    pub fn probe_name_start() {
        assert!(RELINK_NAME_TRACE.replace(Some([0; 4])).is_none());
    }
    pub fn probe_name_read() -> Option<[usize; 4]> {
        RELINK_NAME_TRACE.get()
    }
    pub fn probe_name_end() -> [usize; 4] {
        RELINK_NAME_TRACE.replace(None).unwrap()
    }
    fn probe_name(index: usize, count: usize) {
        if let Some(mut work) = RELINK_NAME_TRACE.get() {
            work[index] += 1;
            work[index + 1] += count;
            RELINK_NAME_TRACE.set(Some(work));
        }
    }

    impl Clone for SymbolName {
        fn clone(&self) -> Self {
            probe_name(0, self.0.len());
            Self(self.0.clone())
        }
    }

    impl std::hash::Hash for SymbolName {
        fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
            probe_name(2, self.0.len());
            std::hash::Hash::hash(&self.0, state);
        }
    }
    """)
    path.write_text(text)

    path = Path("rust/engine/ironhorse-vm/src/symbols.rs")
    text = path.read_text()
    text = once(text, "impl SymbolIds {", """impl SymbolIds {
        pub(crate) fn probe_table(&self) -> (usize, usize) {
            (self.ids.len(), self.ids.capacity())
        }
    """)
    path.write_text(text)

    path = Path("rust/engine/ironhorse-vm/src/interp/link.rs")
    text = path.read_text()
    anchor = """    pub(super) fn relink_crank_tracking_changes(
        &mut self,
        bytecode: &[u8],
        crank_names: &[SymbolName],
        may_have_changed: &mut bool,
    ) -> Result<Vec<u8>, RelinkError> {"""
    text = once(text, anchor, """    fn probe_name_stage(label: &str, before: Option<[usize; 4]>) {
            if let Some(before) = before {
                let end = ironhorse_text::probe_name_read().unwrap();
                println!("segment label={label} clones={} copy_bytes={} owned_hashes={} owned_hash_bytes={}",
                    end[0] - before[0], end[1] - before[1], end[2] - before[2], end[3] - before[3]);
            }
        }

        fn probe_name_order(&self, len: usize) -> u64 {
            let mut order = 0xcbf29ce484222325u64;
            for name in self.symbol_names.iter().take(len) {
                order = (order ^ name.as_bytes().len() as u64).wrapping_mul(0x100000001b3);
                for byte in name.as_bytes() {
                    order = (order ^ u64::from(*byte)).wrapping_mul(0x100000001b3);
                }
            }
            order
        }

    """ + anchor + """
            let len = self.symbol_names.len();
            let cap = self.symbol_names.capacity();
            let (map_len, map_cap) = self.symbol_ids.probe_table();
            let floor = self.installed_names_len;
            let digest = self.probe_name_order(len);
            let history_bytes: usize = self.symbol_names.iter().map(|name| name.as_bytes().len()).sum();
            ironhorse_text::probe_name_start();
            let result = self.probe_relink_body(bytecode, crank_names, may_have_changed);
            let work = ironhorse_text::probe_name_end();
            let (next_map_len, next_map_cap) = self.symbol_ids.probe_table();
            let suffix: Vec<_> = self.symbol_names.iter().skip(len)
                .map(|name| name.as_bytes().iter().map(|byte| format!("{byte:02x}")).collect::<String>())
                .collect();
            println!("relink historical={len} history_bytes={history_bytes} artifact={} novel={}             forward_cap={cap}->{} map_size={map_len}->{next_map_len} map_cap={map_cap}->{next_map_cap}             floor={floor}->{} prefix_preserved={} positional={} clones={} copy_bytes={} owned_hashes={} owned_hash_bytes={} suffix={}",
                crank_names.len(), self.symbol_names.len() - len, self.symbol_names.capacity(),
                self.installed_names_len, digest == self.probe_name_order(len), self.symbol_ids.is_positional(),
                work[0], work[1], work[2], work[3], if suffix.is_empty() { "-".into() } else { suffix.join(",") });
            result
        }

    """ + anchor.replace("pub(super) fn relink_crank_tracking_changes", "fn probe_relink_body"))

    for label, statement in (
        ("forward-bind", "        *self.symbol_names = names.to_vec();"),
        ("reverse-bind", "        self.symbol_ids.bind(names);"),
        ("forward-extend", "            let mut extended = self.symbol_names.clone();"),
    ):
        spaces = statement[:len(statement) - len(statement.lstrip())]
        text = once(text, statement,
                    f"{spaces}let probe_name_before = ironhorse_text::probe_name_read();\n"
                    + statement + f'\n{spaces}Self::probe_name_stage("{label}", probe_name_before);')

    if variant == "candidate":
        anchor = "            if append_positionally {"
        text = once(text, anchor, anchor.replace("append_positionally",
            'append_positionally && std::env::var_os("IH_RELINK_FORCE_REBIND").is_none()'))
        start = text.index("    fn probe_relink_body(")
        end = text.index('    /// `%ThrowTypeError%`', start)
        body = text[start:end]
        assert body.count("self.prepare_pending_intrinsic_keys();") == 2
        body = body.replace("self.prepare_pending_intrinsic_keys();", """
            if !(std::env::var_os("IH_RELINK_SKIP_INSTALL").is_some()
                && crank_names.iter().any(|name| name.as_str() == Some("oldMarker"))
                && !crank_names.iter().any(|name| name.as_str() == Some("pad"))) {
                self.prepare_pending_intrinsic_keys();
            }
        """)
        text = text[:start] + body + text[end:]
    path.write_text(text)

# Test-only duplicate symbol injection occurs before Entry hashing and real
# DeliveryMachine relink. Alternate the duplicated ID across references.
path = Path("rust/endo/src/ironhorse_delivery.rs")
text = path.read_text()
anchor = """        Ok(Self { code, symbols })"""
text = once(text, anchor, """        if source.contains("RELINK_DUPLICATE_ATOM") {
            let mut names = parse_symbols(&symbols);
            let matching = |want: &str| names.iter().position(|name| name.as_str() == Some(want)).unwrap();
            let first = matching("zzRelinkNovel") as u16 + 1;
            let surrogate = matching("zzSurrogateMarker");
            names[surrogate] = ironhorse_vm::SymbolName::from_units(&[0xd800]);
            names.push(ironhorse_vm::SymbolName::from("zzRelinkNovel"));
            let duplicate = names.len() as u16;
            let mut references = 0;
            let code = ironhorse_vm::opcode::remap_ids(&code, |id| {
                if id == first {
                    references += 1;
                    return Some(if references % 2 == 0 { duplicate } else { first });
                }
                Some(id)
            }).unwrap();
            assert!(references >= 2);
            let mut symbols = (duplicate + 1).to_le_bytes().to_vec();
            for name in names {
                symbols.extend_from_slice(name.as_bytes());
                symbols.push(0);
            }
            return Ok(Self { code, symbols });
        }
        Ok(Self { code, symbols })""")
path.write_text(text)
