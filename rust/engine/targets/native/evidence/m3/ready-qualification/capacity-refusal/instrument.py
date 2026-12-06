"""Inject real allocation ceilings at the pending installer's entry."""

from pathlib import Path

path = Path("rust/engine/ironhorse-vm/src/interp/link.rs")
source = path.read_text()


def replace(old, new):
    global source
    assert source.count(old) == 1, old
    source = source.replace(old, new)


replace(
    "impl Interp {",
    """thread_local! {
    static PROBE_INSTALL_LIMIT: std::cell::Cell<Option<&'static str>> =
        const { std::cell::Cell::new(None) };
}

impl Interp {""",
)
replace(
    "    pub(super) fn install_pending_intrinsics(&mut self) {",
    """    pub fn probe_limit_required_install(resource: &'static str) {
        assert!(matches!(resource, "slot" | "chunk"));
        assert!(PROBE_INSTALL_LIMIT.replace(Some(resource)).is_none());
    }

    fn probe_pending_install_state(&self) -> String {
        let own = |constructor, owner: SlotIndex, key| {
            let id = self.symbol_ids.get(key).copied();
            let present = id.is_some_and(|id| self.find_property(owner, id).is_some());
            format!("{constructor}.{key}={present}")
        };
        format!(
            "floor={} names={} slots={} live={} bytes={} {} {} {}",
            self.installed_names_len, self.symbol_names.len(), self.slots.capacity(),
            self.slots.live_count(), self.chunks.byte_size(),
            own("Map", self.intrinsic_prototype("Map"), "get"),
            own("WeakMap", self.intrinsic_prototype("WeakMap"), "get"),
            own("Intl", self.intl_object, "__ironhorseDataVersion"),
        )
    }

    pub fn probe_report_required_install(&self) -> String {
        self.probe_pending_install_state()
    }

    pub fn probe_acquisition_id_exhaustion() {
        fn machine() -> Interp {
            let mut vm = Interp::new();
            vm.link_intrinsics(&[]);
            let first = vm.intern_static_key_unmetered("all");
            let mut names = vm.program_symbol_names().to_vec();
            names.push("all".into());
            vm.bind_program_symbols(&names);
            vm.installed_names_len = usize::from(first);
            vm.next_symbol_key_id = u16::try_from(names.len() + 2).unwrap();
            assert!(!vm.symbol_ids.is_positional());
            assert!(!vm.id_space_exhausted);
            vm
        }

        let mut legacy = machine();
        legacy.environment.may_have_unrecorded_global_properties = true;
        legacy.install_pending_intrinsics();
        let mut readiness = machine();
        readiness.prepare_typed_array_iterator_intrinsics();
        assert!(legacy.id_space_exhausted && readiness.id_space_exhausted);
        assert_eq!(legacy.program_symbol_names(), readiness.program_symbol_names());
        assert_eq!(legacy.installed_names_len, readiness.installed_names_len);
        for name in ["all", "resolve", "then"] {
            assert_eq!(legacy.symbol_ids.get(name), readiness.symbol_ids.get(name));
        }
        assert_eq!(legacy.meter.raw(), readiness.meter.raw());
        assert_eq!(legacy.environment.binding_names, readiness.environment.binding_names);
        println!(
            "id-control exhausted={} floor={} names={} all={} resolve={} then={} raw={}",
            readiness.id_space_exhausted, readiness.installed_names_len,
            readiness.symbol_names.len(), readiness.symbol_ids.get("all").unwrap(),
            readiness.symbol_ids.get("resolve").unwrap(),
            readiness.symbol_ids.get("then").unwrap(), readiness.meter.raw(),
        );
    }

    pub(super) fn install_pending_intrinsics(&mut self) {
        let floor = self.installed_names_len;
        let late = |name: &str| self.symbol_ids.get(name)
            .is_some_and(|&id| usize::from(id) > floor);
        if self.meter.delivery.is_none() || !late("get") || !late("__ironhorseDataVersion") {
            self.capacity_probe_install_body();
            return;
        }

        let selected = PROBE_INSTALL_LIMIT.take();
        let limit = match selected {
            Some("slot") => {
                let ceiling = self.slots.capacity() + 1;
                self.set_slot_ceiling(ceiling).unwrap();
                u64::from(ceiling)
            }
            Some("chunk") => {
                let ceiling = self.chunks.byte_size() as u64 + self.chunks.side_reserved();
                self.set_chunk_ceiling(ceiling.try_into().unwrap()).unwrap();
                ceiling
            }
            None => 0,
            _ => unreachable!(),
        };
        let raw = self.meter.delivery.as_ref().unwrap().raw;
        println!("install enter resource={} limit={limit} raw={raw} {}",
            selected.unwrap_or("funded"), self.probe_pending_install_state());
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.capacity_probe_install_body();
        }));
        assert_eq!(self.meter.delivery.as_ref().unwrap().raw, raw);
        println!("install leave resource={} refused={} raw={raw} {}",
            selected.unwrap_or("funded"), outcome.is_err(), self.probe_pending_install_state());
        if let Err(error) = outcome {
            std::panic::resume_unwind(error);
        }
    }

    fn capacity_probe_install_body(&mut self) {""",
)
path.write_text(source)
