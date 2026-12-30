//! ECMA-402 `get Intl.Collator.prototype.compare` is an accessor of the
//! prototype: the getter is named `get compare`, has length 0 and no setter,
//! and brands its receiver; it returns the collator's cached
//! `[[BoundCompare]]`, an anonymous length-2 function. Reflection and a
//! guest redefinition of the prototype's `compare` see the accessor, not a
//! property read special-cased on the instance. Expected values follow
//! test262 `intl402/Collator/prototype/compare/{builtin,length,name,prop-desc}.js`
//! and `intl402/Collator/prototype/this-value-not-collator.js`; the pinned XS
//! build has no Intl to compare with.
use ironhorse_vm::{parse_symbols, Interp};

fn run(source: &str) -> String {
    let mut vm = Interp::new();
    let (code, symbols) = ironhorse_compile::compile_atoms(source).unwrap();
    let code = vm.relink_crank(&code, &parse_symbols(&symbols)).unwrap();
    let out = vm.run(&code);
    assert!(out.completed, "{source}: {:?}", out.halt);
    out.result
}

#[test]
fn compare_is_an_accessor_of_the_prototype() {
    assert_eq!(
        run(
            "var d = Object.getOwnPropertyDescriptor(Intl.Collator.prototype, 'compare');
             [typeof d.get, d.set, d.enumerable, d.configurable, 'value' in d].join()"
        ),
        "function,,false,true,false"
    );
    assert_eq!(
        run(
            "var g = Object.getOwnPropertyDescriptor(Intl.Collator.prototype, 'compare').get;
             var n = Object.getOwnPropertyDescriptor(g, 'name');
             var l = Object.getOwnPropertyDescriptor(g, 'length');
             [n.value, n.writable, n.enumerable, n.configurable,
              l.value, l.writable, l.enumerable, l.configurable,
              Object.getPrototypeOf(g) === Function.prototype,
              Object.prototype.hasOwnProperty.call(g, 'prototype')].join()"
        ),
        "get compare,false,false,true,0,false,false,true,true,false"
    );
}

#[test]
fn the_getter_brands_its_receiver() {
    assert_eq!(
        run(
            "var g = Object.getOwnPropertyDescriptor(Intl.Collator.prototype, 'compare').get;
             [undefined, null, 1, {}, Intl.Collator.prototype, new Intl.NumberFormat()]
               .map(function (v) {
                 try { g.call(v); return 'ok'; } catch (e) { return e.constructor.name; }
               }).join()"
        ),
        "TypeError,TypeError,TypeError,TypeError,TypeError,TypeError"
    );
}

#[test]
fn the_bound_compare_is_cached_anonymous_and_compares() {
    assert_eq!(
        run("var c = new Intl.Collator('en');
             var f = c.compare;
             [f === c.compare, f.name === '', f.length,
              ['c', 'a', 'b'].sort(f).join(''), f('a', 'b'), f.call(null, 'b', 'a'),
              new Intl.Collator('en').compare === f].join()"),
        "true,true,2,abc,-1,1,false"
    );
}

#[test]
fn a_redefined_prototype_compare_is_what_an_instance_reads() {
    assert_eq!(
        run("Object.defineProperty(Intl.Collator.prototype, 'compare', {
               get: function () { return 'mine'; }, configurable: true
             });
             new Intl.Collator('en').compare"),
        "mine"
    );
}
