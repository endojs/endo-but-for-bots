//! Native witnesses for private references under inherited expression forms.

#![cfg(feature = "conformance-cli")]

#[path = "support/script_oracle.rs"]
mod script_oracle;

use pigiron::{
    compiler::ScriptProfile,
    heap::Value,
    store::{MemoryStore, Store},
    vm::{create_private_class_elements_compartment, GuestError},
};
use script_oracle::Outcome;

fn check(source: &str, expected: Outcome<'_>) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_private_class_elements_compartment(&mut group, 1, &[]).unwrap();
    script_oracle::check(
        &mut group,
        ScriptProfile::PrivateClassElements,
        source,
        expected,
    );
}

#[test]
fn private_calls_keep_the_actual_receiver_and_get_before_arguments() {
    check(
        r#"
        let log = '';
        class Base { add(v) { return this.public + v; } }
        class C extends Base {
            public = 3;
            #method(v) { return super.add(v); }
            get #getter() {
                log += 'g';
                return function (v) { return this.public + v; };
            }
            #tag(template, value) {
                return this.public + template[0] + value + template.raw[1];
            }
            run() {
                const grouped = (this.#method)(2);
                const spread = (this.#getter)(...[(log += 'a', 4)]);
                const tag = (this.#tag)`x${8}y`;
                let lost;
                try { (0, this.#method)(2); }
                catch (error) { lost = error instanceof TypeError; }
                return grouped === 5 && spread === 7 && tag === '3x8y' && lost;
            }
        }
        [new C().run(), log];
    "#,
        Outcome::Array(&[
            Value::Bool(true),
            Value::String("ga".encode_utf16().collect()),
        ]),
    );
}

#[test]
fn private_direct_targets_use_both_set_modes_and_all_four_update_modes() {
    check(
        r#"
        let log = '', reads = 0, writes = 0;
        class C {
            #value = 1;
            get #pair() { reads++; log += 'r'; return this.#value; }
            set #pair(v) { writes++; log += 'w'; this.#value = v; }
            run() {
                const assigned = this.#pair = (log += 'a', 2);
                const compound = this.#pair += (log += 'b', 3);
                const preinc = ++this.#pair;
                const predec = --this.#pair;
                const postinc = this.#pair++;
                const postdec = this.#pair--;
                for (this.#pair of [12]) {}
                for (this.#pair in {k: 0}) {}
                return assigned === 2 && compound === 5 && preinc === 6 && predec === 5
                    && postinc === 5 && postdec === 6 && this.#value === 'k';
            }
        }
        new C().run() && reads === 5 && writes === 8 && log === 'awrbwrwrwrwrwww';
    "#,
        Outcome::Value(Value::Bool(true)),
    );
}

#[test]
fn private_members_cover_unicode_lone_accessors_and_generator_receivers() {
    check(
        r#"
        class C {
            #\u{10400}\u200c = 7;
            #if() { return this.#𐐀\u200c; }
            get #onlyGet() { return this.#if(); }
            set #onlySet(value) { this.#𐐀\u200c = value; }
            *#values() { yield this.#onlyGet; }
            async #read() { return this.#onlyGet; }
            run() {
                let missingGetter, missingSetter;
                try { this.#onlySet; }
                catch (error) { missingGetter = error instanceof TypeError; }
                try { this.#onlyGet = 9; }
                catch (error) { missingSetter = error instanceof TypeError; }
                this.#onlySet = 8;
                return missingGetter && missingSetter && this.#values().next().value === 8
                    && this.#read() instanceof Promise && #if in this;
            }
        }
        new C().run();
    "#,
        Outcome::Value(Value::Bool(true)),
    );
}

#[test]
fn private_membership_rejects_a_primitive() {
    check(
        "class C { #x; static has(o) { return #x in o; } } C.has(3);",
        Outcome::Abrupt(GuestError::TypeError),
    );
}
