"""Add name-floor tracing to a disposable copy of native delivery."""
from pathlib import Path

path = Path("rust/endo/src/ironhorse_delivery.rs")
source = path.read_text()


def replace(old, new):
    global source
    assert source.count(old) == 1, old
    source = source.replace(old, new)


replace(
    "fn execute_script(",
    """fn probe_names(vm: &Interp) -> String {
    let names = vm.program_symbol_names();
    let floor = vm.installed_names_floor() as usize;
    let id = |key| names.iter().position(|name| name.as_str() == Some(key))
        .map_or(0, |index| index + 1);
    let late_dependencies = [
        "slice", "concat", "map", "filter", "union", "intersection",
        "difference", "symmetricDifference", "isSubsetOf", "isSupersetOf",
        "isDisjointFrom", "all", "allSettled", "race", "any", "catch",
        "finally", "resolve",
    ].iter().filter(|&&key| id(key) == 0 || id(key) > floor).count();
    format!("{floor}:{}:{}:{}:{late_dependencies}", names.len(),
        id("earlierInstallerReplay"), id("next"))
}

fn execute_script(""",
)
replace(
    """        let vm = session.machine_mut();
        vm.relink_native_delivery(&entry.code, &names)
            .and_then(|code| match standalone {""",
    """        let vm = session.machine_mut();
        let before = probe_names(vm);
        vm.relink_native_delivery(&entry.code, &names)
            .and_then(|code| {
            let relinked = probe_names(vm);
            let result = match standalone {""",
)
replace(
    """                    vm.run_combined_lookup_delivery_controlled(code.into(), limits, control)
                }
            })""",
    """                    vm.run_combined_lookup_delivery_controlled(code.into(), limits, control)
                }
            };
            let after = probe_names(vm);
            if let Ok(outcome) = &result {
                println!("probe entry before={before} relinked={relinked} after={after} raw={} gross={} dispatches={}",
                    outcome.receipt.raw, outcome.gross_raw, outcome.dispatched);
            } else {
                println!("probe refusal before={before} relinked={relinked} after={after}");
            }
            result
            })""",
)
replace(
    "        Ok((session, small_state_len))",
    """        println!("probe attach frontier={} state={}", snapshot.frontier,
            probe_names(session.machine_mut()));
        Ok((session, small_state_len))""",
)
path.write_text(source)
