from pathlib import Path

vm = Path("rust/engine/ironhorse-vm/src/interp/delivery.rs")
source = vm.read_text()

def once(source, old, new):
    assert source.count(old) == 1, old
    return source.replace(old, new)

source = once(
    source,
    "        let mut may_have_changed = false;",
    '''        let before = self.symbol_names.len();
        let floor = self.installed_names_len;
        let before_dispatch = self.n_dispatched;
        let capacity = self.symbol_ids.probe_capacity();
        let mut may_have_changed = false;''',
)
source = once(
    source,
    "        let refusal = if may_have_changed {",
    '''        println!("relink code={} artifact_names={} names={}->{} floor={}->{} quiescent={} dispatch_delta={} inverse_capacity={}->{} result={:?}",
            bytecode.len(), names.len(), before, self.symbol_names.len(), floor,
            self.installed_names_len, self.is_quiescent(), self.n_dispatched - before_dispatch, capacity, self.symbol_ids.probe_capacity(),
            result.as_ref().map(|outcome| outcome.as_ref().map(Vec::len)));
        let refusal = if may_have_changed {''',
)
source = once(
    source,
    '''        if let Some(error) = control.interruption() {
            return Err(error);
        }
        self.meter.delivery''',
    '''        if let Some(error) = control.interruption() {
            println!("entry interruption={error:?} quiescent={} jobs={} hosts={}", self.is_quiescent(), self.has_pending_jobs(), self.host_function_owners.len());
            return Err(error);
        }
        self.meter.delivery''',
)
vm.write_text(source)

ids = Path("rust/engine/ironhorse-vm/src/symbols.rs")
ids.write_text(once(ids.read_text(), "impl SymbolIds {", """impl SymbolIds {
    pub(crate) fn probe_capacity(&self) -> usize {
        self.ids.capacity()
    }
"""))

adapter = Path("rust/endo/src/ironhorse_delivery.rs")
source = adapter.read_text()
source = once(
    source,
    "            entries.insert(name.to_owned(), Entry::compile(source)?);",
    '''            let mut entry = Entry::compile(source)?;
            if name == "malformed" {
                entry.code.truncate(1);
            }
            entries.insert(name.to_owned(), entry);''',
)
source = once(
    source,
    "        let mut session = self.session.take().expect(\"ready session\");",
    '''        if std::env::var_os("IH_PRELINK_CANCEL_EARLY").is_some()
            && control.cancellation.as_ref().is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Relaxed))
        {
            println!("diagnostic early refusal before parse/relink");
            return Err(self.reset_after_error(Error::Cancelled));
        }
        let mut session = self.session.take().expect("ready session");''',
)
adapter.write_text(source)
