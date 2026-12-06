"""Observe installer work and add red controls to a disposable engine tree."""

from pathlib import Path
import sys


mode = sys.argv[1]
path = Path("rust/engine/ironhorse-vm/src/interp/link.rs")
source = path.read_text()


def replace(old, new):
    global source
    assert source.count(old) == 1, old
    source = source.replace(old, new)


replace(
    "impl Interp {",
    """thread_local! {
    static READY_INSTALL_ROWS: std::cell::Cell<(usize, usize)> =
        const { std::cell::Cell::new((0, 0)) };
    static READY_PROOF_LOOKUPS: std::cell::Cell<(usize, usize)> =
        const { std::cell::Cell::new((0, 0)) };
}

fn probe_ready_rows(surface: usize, global: usize) {
    READY_INSTALL_ROWS.with(|rows| {
        let (prior_surface, prior_global) = rows.get();
        rows.set((prior_surface + surface, prior_global + global));
    });
}

impl Interp {""",
)
replace(
    "    pub(super) fn install_pending_intrinsics(&mut self) {",
    """    pub(super) fn install_pending_intrinsics(&mut self) {
        READY_INSTALL_ROWS.set((0, 0));
        let floor = self.installed_names_len;
        let size = self.symbol_names.len();
        let bindings = self.environment.binding_names.len();
        let slots = self.slots.live_count();
        let armed = self.meter.delivery.is_some();
        let before = self.meter.delivery.as_ref().map(|runtime| runtime.ready_probe_meter());
        self.probe_ready_install_body();
        let (surface, globals) = READY_INSTALL_ROWS.replace((0, 0));
        let (raw, gross, polls) = self.ready_probe_difference(before);
        if armed || surface != 0 || globals != 0 {
            println!("ready installer armed={armed} floor={floor}->{} table={size}->{} bindings={bindings}->{} live={slots}->{} surface_rows={surface} global_rows={globals} raw={raw} gross={gross} polls={polls}",
                self.installed_names_len, self.symbol_names.len(),
                self.environment.binding_names.len(), self.slots.live_count());
        }
    }

    fn ready_probe_difference(&self, before: Option<(u128, u128, usize)>) -> (u128, u128, usize) {
        before.map_or((0, 0, 0), |(raw, gross, polls)| {
            let (after_raw, after_gross, after_polls) =
                self.meter.delivery.as_ref().unwrap().ready_probe_meter();
            (after_raw - raw, after_gross - gross, after_polls - polls)
        })
    }

    pub(super) fn ready_probe_after_preparation(&mut self) {
        if let Some(runtime) = &mut self.meter.delivery {
            runtime.ready_probe_schedule_cancellation();
        }
    }

    fn probe_ready_install_body(&mut self) {""",
)
for loop in (
    "for &(proto, mname, mfunc) in &methods {",
    "for (proto, pname, value) in &data {",
    "for &(proto, key, getter, setter, guard) in &accessors {",
    "for (owner, pname, value) in &vdata {",
    "for (name, value) in &wks {",
):
    replace(loop, f"{loop}\n            probe_ready_rows(1, 0);")
replace(
    """            .filter_map(|name| {
                self.symbol_ids""",
    """            .filter_map(|name| {
                probe_ready_rows(0, 1);
                self.symbol_ids""",
)
global_loop = (
    '        for name in ["undefined", "NaN", "Infinity", "globalThis"] {'
    if mode == "retained"
    else "        for &name in VALUE_GLOBAL_NAMES {"
)
replace(
    global_loop + "\n            if let Some",
    global_loop + "\n            probe_ready_rows(0, 1);\n            if let Some",
)
if mode != "retained":
    replace(
        "    pub(super) fn derive_prepared_iterator_surface(&mut self) {",
        """    pub(super) fn derive_prepared_iterator_surface(&mut self) {
        READY_PROOF_LOOKUPS.set((0, 0));
        self.probe_ready_derive_body();
        let (lookups, history) = READY_PROOF_LOOKUPS.replace((0, 0));
        println!("ready proof established={} floor={} table={} lookups={lookups} history={history}",
            self.intrinsic_link_slots.prepared_iterator_surface.is_some(),
            self.installed_names_len, self.symbol_names.len());
    }

    fn probe_ready_derive_body(&mut self) {""",
    )
    replace(
        "        let covered = |name: &str| {",
        """        let covered = |name: &str| {
            let (lookups, history) = READY_PROOF_LOOKUPS.get();
            READY_PROOF_LOOKUPS.set((lookups + 1, history));""",
    )
    replace(
        "                covered(name).is_some_and(|id| self.environment.binding_names.contains(&id))",
        """                covered(name).is_some_and(|id| {
                    let (lookups, history) = READY_PROOF_LOOKUPS.get();
                    READY_PROOF_LOOKUPS.set((lookups, history + 1));
                    self.environment.binding_names.contains(&id)
                })""",
    )
    prep = "    pub(super) fn prepare_typed_array_iterator_intrinsics(&mut self) {"
    if prep not in source:
        prep = "    pub(in crate::interp) fn prepare_typed_array_iterator_intrinsics(&mut self) {"
    replace(
        prep,
        prep + """
        let floor = self.installed_names_len;
        let size = self.symbol_names.len();
        let bindings = self.environment.binding_names.len();
        let armed = self.meter.delivery.is_some();
        let before = self.meter.delivery.as_ref().map(|runtime| runtime.ready_probe_meter());
        self.probe_ready_prepare_body();
        self.ready_probe_after_preparation();
        let (raw, gross, polls) = self.ready_probe_difference(before);
        println!("ready preparation armed={armed} floor={floor}->{} table={size}->{} bindings={bindings}->{} raw={raw} gross={gross} polls={polls}",
            self.installed_names_len, self.symbol_names.len(), self.environment.binding_names.len());
    }

    fn probe_ready_prepare_body(&mut self) {
        if std::env::var("IH_READY_CONTROL").as_deref() == Ok("unsafe") {
            self.installed_names_len = self.symbol_names.len();
            self.environment.globals_caught_up_at = Some(self.intrinsic_global_catch_up_sizes());
            return;
        }""",
    )
    replace(
        """        }) {
            self.installed_names_len = self.symbol_names.len();
            self.environment.globals_caught_up_at = Some(self.intrinsic_global_catch_up_sizes());
        } else {
            self.install_pending_intrinsics();
        }""",
        """        }) {
            if std::env::var("IH_READY_CONTROL").as_deref() == Ok("disabled") {
                self.install_pending_intrinsics();
            } else {
                self.installed_names_len = self.symbol_names.len();
                self.environment.globals_caught_up_at = Some(self.intrinsic_global_catch_up_sizes());
            }
        } else {
            self.install_pending_intrinsics();
        }""",
    )
path.write_text(source)

if mode == "retained":
    path = Path("rust/engine/ironhorse-vm/src/interp/iterable.rs")
    source = path.read_text()
    replace(
        "        self.install_pending_intrinsics();",
        """        self.install_pending_intrinsics();
        if typed_array_source {
            self.ready_probe_after_preparation();
        }""",
    )
    path.write_text(source)

path = Path("rust/engine/ironhorse-vm/src/interp/delivery.rs")
source = path.read_text()
replace(
    "    gross_raw: u128,",
    "    gross_raw: u128,\n    ready_probe_polls: usize,\n    ready_probe_cancel: bool,",
)
replace(
    "            gross_raw: 0,",
    "            gross_raw: 0,\n            ready_probe_polls: 0,\n            ready_probe_cancel: false,",
)
replace(
    "    pub(crate) fn check(&mut self) -> MeterCheck {",
    """    pub(super) fn ready_probe_meter(&self) -> (u128, u128, usize) {
        (self.raw, self.gross_raw, self.ready_probe_polls)
    }

    pub(super) fn ready_probe_schedule_cancellation(&mut self) {
        self.ready_probe_cancel = self.control.cancellation.is_some();
    }

    pub(crate) fn check(&mut self) -> MeterCheck {
        self.ready_probe_polls += 1;
        if std::mem::take(&mut self.ready_probe_cancel) {
            self.control.cancellation.as_ref().unwrap().store(true, Ordering::Relaxed);
            println!("ready cancellation ordinal={} raw={} gross={}",
                self.ready_probe_polls, self.raw, self.gross_raw);
        }""",
)
path.write_text(source)
