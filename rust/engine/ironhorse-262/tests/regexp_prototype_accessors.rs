//! `%RegExp.prototype%`'s `source`, `flags` and per-flag accessors are real
//! accessor properties: reflection sees them, their getters check `this`
//! (answering `undefined` and `"(?:)"` for the prototype itself), `flags`
//! reads each flag accessor generically, and a guest redefinition of one
//! is observed by `flags` and `toString`. Each snippet is dual-run against
//! the XS oracle; the gate is completion and result agreement.

use ironhorse_262::{dual_run, Agreement};

fn agrees(source: &str) {
    let run = dual_run(source).expect("the pinned XS oracle machine must start");
    assert_eq!(run.agreement, Agreement::BothComplete, "{source}: {run:?}");
    assert!(run.result_agrees, "{source}: {run:?}");
}

const NAMES: [&str; 10] = [
    "dotAll",
    "flags",
    "global",
    "hasIndices",
    "ignoreCase",
    "multiline",
    "source",
    "sticky",
    "unicode",
    "unicodeSets",
];

#[test]
fn reflection_sees_the_accessors() {
    agrees("Object.getOwnPropertyNames(RegExp.prototype).join()");
    for name in NAMES {
        agrees(&format!(
            "var d = Object.getOwnPropertyDescriptor(RegExp.prototype, '{name}'); \
             [typeof d.get, d.set, d.enumerable, d.configurable, d.get.name, d.get.length].join()"
        ));
    }
}

#[test]
fn getters_check_this() {
    for name in NAMES {
        for this in ["RegExp.prototype", "/a/gimsyd", "({})", "3", "undefined"] {
            agrees(&format!(
                "var r; try {{ r = String(Object.getOwnPropertyDescriptor(RegExp.prototype, \
                 '{name}').get.call({this})); }} catch (e) {{ r = e.constructor.name + ': ' + \
                 e.message; }} r"
            ));
        }
    }
}

#[test]
fn flags_reads_each_flag_accessor() {
    agrees(
        "var seen = ''; var o = {}; \
         ['hasIndices', 'global', 'ignoreCase', 'multiline', 'dotAll', 'unicode', \
          'unicodeSets', 'sticky'].forEach(function (k) { \
           Object.defineProperty(o, k, { get: function () { seen += k[0]; return k !== 'unicode'; } }); \
         }); \
         Object.getOwnPropertyDescriptor(RegExp.prototype, 'flags').get.call(o) + ' ' + seen",
    );
}

#[test]
fn a_redefined_accessor_is_observed() {
    agrees(
        "Object.defineProperty(RegExp.prototype, 'global', { get: function () { return 'G'; } }); \
         var r = /a/i; [r.global, r.flags, r.toString(), String(r)].join()",
    );
    agrees(
        "Object.defineProperty(RegExp.prototype, 'flags', { value: 'zz' }); \
         [/a/g.flags, /a/g.toString()].join()",
    );
    agrees(
        "var r = /a/y; Object.defineProperty(r, 'sticky', { value: false }); \
         [r.flags, r.sticky, 'a-b-c'.split(/-/).join()].join()",
    );
}

#[test]
fn the_string_protocols_still_read_the_flags() {
    agrees(
        "['aXbXc'.replace(/x/gi, '-'), 'aXb'.match(/x/i).index, \
          Array.from('a1b2'.matchAll(/\\d/g)).length, 'a1b2'.split(/\\d/).length, \
          'a1b2'.search(/\\d/)].join()",
    );
}
