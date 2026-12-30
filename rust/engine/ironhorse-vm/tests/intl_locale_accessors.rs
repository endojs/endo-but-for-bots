//! `Intl.Locale`'s twelve component properties are accessors of
//! `%Intl.Locale.prototype%` (ECMA-402 14.3.3 to 14.3.14), each `get <name>`
//! with `length` 0 and no setter, non-enumerable and configurable, throwing a
//! TypeError for any receiver without `[[InitializedLocale]]`, the prototype
//! included. Expected values follow test262
//! `intl402/Locale/prototype/<name>/{prop-desc,name,branding}.js`; the pinned
//! XS build has no Intl to compare with.
use ironhorse_vm::{parse_symbols, Interp};

const NAMES: [&str; 12] = [
    "baseName",
    "calendar",
    "caseFirst",
    "collation",
    "firstDayOfWeek",
    "hourCycle",
    "language",
    "numberingSystem",
    "numeric",
    "region",
    "script",
    "variants",
];

fn run(source: &str) -> String {
    let mut vm = Interp::new();
    let (code, symbols) = ironhorse_compile::compile_atoms(source).unwrap();
    let code = vm.relink_crank(&code, &parse_symbols(&symbols)).unwrap();
    let out = vm.run(&code);
    assert!(out.completed, "{source}: {:?}", out.halt);
    out.result
}

#[test]
fn each_component_is_a_prototype_accessor() {
    for name in NAMES {
        let shape = run(&format!(
            "var d = Object.getOwnPropertyDescriptor(Intl.Locale.prototype, '{name}');
             [typeof d.get, d.set, d.enumerable, d.configurable, d.get.name, d.get.length,
              Object.getOwnPropertyDescriptor(d.get, 'name').configurable].join()"
        ));
        assert_eq!(
            shape,
            format!("function,,false,true,get {name},0,true"),
            "{name}"
        );
    }
}

#[test]
fn a_receiver_without_a_locale_slot_is_a_type_error() {
    for name in NAMES {
        let thrown = run(&format!(
            "var get = Object.getOwnPropertyDescriptor(Intl.Locale.prototype, '{name}').get;
             [undefined, null, true, '', Symbol(), 1, {{}}, Intl.Locale.prototype].map(function (v) {{
               try {{ get.call(v); return 'none'; }} catch (e) {{ return e.constructor.name; }}
             }}).join()"
        ));
        assert_eq!(thrown, ["TypeError"; 8].join(","), "{name}");
    }
}

#[test]
fn the_getters_read_the_locale() {
    let read = run(
        "var l = new Intl.Locale('de-Latn-DE-1996-u-ca-gregory-co-phonebk-fw-mon-hc-h23-kf-upper-kn-nu-latn');
         [l.baseName, l.calendar, l.caseFirst, l.collation, l.firstDayOfWeek, l.hourCycle,
          l.language, l.numberingSystem, l.numeric, l.region, l.script, l.variants,
          Object.getOwnPropertyNames(l).length].join('|')",
    );
    assert_eq!(
        read,
        "de-Latn-DE-1996|gregory|upper|phonebk|mon|h23|de|latn|true|DE|Latn|1996|0"
    );
    let absent = run("var l = new Intl.Locale('en');
         [l.calendar, l.region, l.script, l.numeric, typeof l.variants].join('|')");
    assert_eq!(absent, "|||false|undefined");
}

#[test]
fn a_redefined_accessor_is_what_a_read_sees() {
    assert_eq!(
        run(
            "Object.defineProperty(Intl.Locale.prototype, 'language', { get: function () { return 'x'; } });
             new Intl.Locale('fr').language"
        ),
        "x"
    );
    assert_eq!(
        run("delete Intl.Locale.prototype.region;
             String(new Intl.Locale('en-US').region)"),
        "undefined"
    );
}

#[test]
fn options_preserve_attributes_other_extensions_and_private_use() {
    assert_eq!(
        run("new Intl.Locale('en-U-ZZZ-aaa-ca-buddhist-A-foo-X-U-ca-bad', { calendar: 'gregory' }).toString()"),
        "en-a-foo-u-aaa-zzz-ca-gregory-x-u-ca-bad"
    );
    assert_eq!(
        run("new Intl.Locale('en-x-u-ca-gregory', { region: 'GB' }).toString()"),
        "en-GB-x-u-ca-gregory"
    );
}

#[test]
fn unicode_keywords_keep_the_first_value_and_canonicalize_overrides() {
    assert_eq!(
        run(
            "var l = new Intl.Locale('en-u-ca-buddhist-ca-gregory-kn-yes');
             [l.calendar, l.numeric, l.toString()].join()"
        ),
        "buddhist,true,en-u-ca-buddhist-kn"
    );
    assert_eq!(
        run(
            "var l = new Intl.Locale('en-u-ca-gregory', { calendar: 'ISLAMICC' });
             [l.calendar, l.toString()].join()"
        ),
        "islamic-civil,en-u-ca-islamic-civil"
    );
}

#[test]
fn canonical_locale_lists_keep_distinct_extensions_and_sort_subtags() {
    assert_eq!(
        run("Intl.getCanonicalLocales(['en', 'en-x-a', 'EN-X-A', 'sl-rozaj-biske-1994-t-EN-us-m0-din-k0-qwerty']).join()"),
        "en,en-x-a,sl-1994-biske-rozaj-t-en-us-k0-qwerty-m0-din"
    );
}

#[test]
fn regular_grandfathered_ids_canonicalize_before_and_after_overrides() {
    assert_eq!(
        run("new Intl.Locale('cel-gaulish-u-nu-latn', {language:'fr'}).toString()"),
        "fr-u-nu-latn"
    );
    assert_eq!(
        run("new Intl.Locale('cel-x-test', {variants:'gaulish'}).toString()"),
        "xtg-x-test"
    );
}

#[test]
fn locale_information_methods_require_the_internal_slot() {
    for name in [
        "getCalendars",
        "getCollations",
        "getHourCycles",
        "getNumberingSystems",
        "getTimeZones",
        "getTextInfo",
        "getWeekInfo",
    ] {
        assert_eq!(
            run(&format!(
                "var d = Object.getOwnPropertyDescriptor(Intl.Locale.prototype, '{name}');
                 [d.value.name, d.value.length, d.enumerable, d.configurable, d.writable,
                  [Intl.Locale.prototype, Object.create(new Intl.Locale('fr')), new Proxy(new Intl.Locale('fr'), {{}})].every(function (v) {{
                    try {{ d.value.call(v); }} catch (e) {{ return e instanceof TypeError; }}
                  }})].join()"
            )),
            format!("{name},0,false,true,true,true")
        );
    }
}

#[test]
fn locale_preferences_read_slots_and_return_fresh_results() {
    assert_eq!(
        run("var l = new Intl.Locale('fr-CA-u-ca-iso8601-co-emoji-hc-h11-nu-arab');
             Object.defineProperty(l, 'calendar', {get(){throw 1}});
             l.getCalendars().push('changed');
             [l.getCalendars(), l.getCollations(), l.getHourCycles(), l.getNumberingSystems()].join('|')"),
        "iso8601|emoji|h11|arab"
    );
    assert_eq!(
        run("var l = new Intl.Locale('de');
             [l.getCollations(), l.getTimeZones(), l.getTextInfo().direction,
              new Intl.Locale('ar-Latn').getTextInfo().direction,
              new Intl.Locale('en-Arab').getTextInfo().direction].join('|')"),
        "emoji,eor,phonebk||ltr|ltr|rtl"
    );
    assert_eq!(
        run("var l = new Intl.Locale('en-US-u-rg-gbzzzz');
             [l.getTimeZones(), l.getHourCycles(), new Intl.Locale('fr-CA').getHourCycles(),
              new Intl.Locale('th').getCalendars(), new Intl.Locale('fa').getNumberingSystems()].join('|')"),
        "America/Los_Angeles,America/New_York|h23|h23|buddhist,gregory|arabext"
    );
}

#[test]
fn week_info_uses_region_precedence_and_keeps_weekend_independent_of_first_day() {
    assert_eq!(
        run("['fa-JP-u-sd-inka-rg-afzzzz', 'fa-JP-u-sd-inka', 'fa-u-sd-inka', 'fa', 'fa-u-fw-tue'].map(function(t) {
              var l = new Intl.Locale(t);
              l.getWeekInfo().weekend.push(1);
              var info = l.getWeekInfo();
              return info.firstDay + ':' + info.weekend.join();
             }).join('|')"),
        "6:4,5|7:6,7|7:7|6:5|2:5"
    );
}

#[test]
fn a_bare_region_override_or_subdivision_key_names_no_region() {
    // A bare `rg` or `sd` key is stored with the type `true`, which must not
    // be read as the subdivision `tr` + `ue` (Turkey): its first day is
    // Monday and its hour cycle h23, where the United States has Sunday and
    // h12.
    assert_eq!(
        run("['en-US-u-rg', 'en-US-u-sd', 'en-u-sd', 'en-u-rg', 'en-US-u-rg-true'].map(function(t) {
              var l = new Intl.Locale(t);
              return l.getWeekInfo().firstDay + ':' + l.getHourCycles() + ':' + l.getCalendars();
             }).join('|')"),
        "7:h12:gregory|7:h12:gregory|7:h12:gregory|7:h12:gregory|7:h12:gregory"
    );
}
