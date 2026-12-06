// Instrumentation for the standalone eager-vocabulary probe.
impl Interp {
    pub fn observe_eager_vocabulary(&self) {
        fn status<'a>(vm: &Interp, label: &str, names: impl IntoIterator<Item = &'a str>) {
            let names: std::collections::BTreeSet<_> = names.into_iter().collect();
            let mut absent = Vec::new();
            let mut pending = Vec::new();
            for &name in &names {
                match vm.symbol_ids.get(name) {
                    None => absent.push(name),
                    Some(&id) if usize::from(id) > vm.installed_names_len => pending.push(name),
                    _ => {}
                }
            }
            println!(
                "{label} total={} absent={absent:?} pending={pending:?}",
                names.len()
            );
        }

        let vm = self;
        println!(
            "floor {} len {} locked={} positional={} exhausted={} unrecorded={}",
            vm.installed_names_len,
            vm.symbol_names.len(),
            vm.realm().intrinsics().is_locked_down(),
            vm.symbol_ids.is_positional(),
            vm.id_space_exhausted,
            vm.environment.may_have_unrecorded_global_properties
        );
        for (name, cached) in [
            ("next", vm.symbol_ids.get("next").copied()),
            ("value", vm.value_id),
            ("done", vm.done_id),
            ("length", vm.length_id),
            ("then", vm.then_id),
            ("constructor", vm.constructor_id),
            ("prototype", vm.prototype_key_id),
        ] {
            let canonical = vm.symbol_ids.get(name).copied();
            println!("key {name} canonical={canonical:?} cached={cached:?}");
        }
        status(
            vm,
            "suffix triggers",
            DependencyGroup::ALL
                .into_iter()
                .flat_map(|g| g.spellings().iter().copied()),
        );
        status(
            vm,
            "suffix expansion",
            [
                "constructor",
                "size",
                "has",
                "keys",
                "next",
                "value",
                "done",
                "resolve",
                "then",
            ],
        );
        status(
            vm,
            "table-wide triggers",
            [
                "union",
                "intersection",
                "difference",
                "symmetricDifference",
                "isSubsetOf",
                "isSupersetOf",
                "isDisjointFrom",
                "map",
                "filter",
                "take",
                "drop",
                "flatMap",
                "reduce",
                "toArray",
                "forEach",
                "some",
                "every",
                "find",
                "from",
                "fromEntries",
                "AggregateError",
                "sumPrecise",
                "concat",
                "Map",
                "Set",
                "WeakMap",
                "WeakSet",
                "toJSON",
                "groupBy",
                "fromAsync",
            ],
        );
        status(
            vm,
            "table-wide expansion",
            [
                "size",
                "has",
                "keys",
                "values",
                "next",
                "done",
                "value",
                "return",
                "add",
                "set",
                "toISOString",
                "length",
                "then",
            ],
        );
        status(
            vm,
            "boot globals",
            vm.intrinsics
                .keys()
                .copied()
                .chain(["globalThis", "undefined", "NaN", "Infinity"]),
        );
        status(
            vm,
            "prototype methods",
            vm.proto_methods.iter().map(|(_, n, _)| *n),
        );
        status(
            vm,
            "prototype data",
            vm.proto_data.iter().map(|(_, n, _)| *n),
        );
        status(
            vm,
            "prototype value data",
            vm.proto_value_data.iter().map(|(_, n, _)| *n),
        );
        status(
            vm,
            "accessor guards",
            vm.proto_accessors
                .iter()
                .filter_map(|(_, key, _, _, guard)| {
                    matches!(key, ProtoAccessorKey::String(_)).then_some(*guard)
                }),
        );
        status(
            vm,
            "accessor keys",
            vm.proto_accessors
                .iter()
                .filter_map(|(_, key, _, _, _)| match key {
                    ProtoAccessorKey::String(key) => Some(*key),
                    ProtoAccessorKey::WellKnownSymbol(_) => None,
                }),
        );
        status(
            vm,
            "symbol constants",
            vm.well_known_symbols.iter().map(|(name, _)| *name),
        );
        status(
            vm,
            "Date and TypedArray gates",
            ["Date"]
                .into_iter()
                .chain(TYPED_ARRAY_TYPES.iter().map(|ty| ty.name)),
        );
        status(
            vm,
            "Error stack gates",
            [
                "Error",
                "EvalError",
                "RangeError",
                "ReferenceError",
                "SyntaxError",
                "TypeError",
                "URIError",
                "AggregateError",
                "SuppressedError",
                "stack",
            ],
        );
        let missing = vm.missing_environment_global_bindings(|_| true);
        println!("missing environment globals {missing:?}");
    }
}
