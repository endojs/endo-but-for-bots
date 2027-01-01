//! ECMA-402 Locale information. Like the formatters, use fixed preferences
//! independent of the host. The regional defaults below follow CLDR 48,
//! with likely regions and language overrides for the retained locale set.

use super::{locale::valid_region, LocaleData};

type Lookup = fn(&LocaleData) -> Info;

/// Install and dispatch from the same table. The index is internal, like
/// the prototype's component getter index.
pub(super) const METHODS: [(&str, Lookup); 7] = [
    ("getCalendars", |l| {
        preference(l, "ca", || Info::List(calendars(&effective_region(l))))
    }),
    ("getCollations", |l| {
        preference(l, "co", || Info::List(collations(&l.language)))
    }),
    ("getHourCycles", |l| {
        preference(l, "hc", || {
            Info::Preference(hour_cycle(&l.language, &effective_region(l)).into())
        })
    }),
    ("getNumberingSystems", |l| {
        preference(l, "nu", || Info::Preference(numbering_system(l).into()))
    }),
    ("getTextInfo", |l| Info::Direction(direction(l))),
    ("getTimeZones", |l| match l.region.as_deref() {
        Some(region) => Info::Zones(time_zones(Some(region))),
        None => Info::NoRegion,
    }),
    ("getWeekInfo", |l| week(l, &effective_region(l))),
];

/// An explicit keyword (including an options override) yields a singleton
/// instead of the profile's preferences. A bare key has the empty type.
fn preference(locale: &LocaleData, key: &str, defaults: impl FnOnce() -> Info) -> Info {
    match locale.unicode.get(key) {
        Some(value) if value == "true" => Info::Preference(String::new()),
        Some(value) => Info::Preference(value.clone()),
        None => defaults(),
    }
}

/// Locale information and supportedValuesOf share the profile's sorted
/// primary identifiers. UTC has no associated territory.
pub(super) fn time_zones(region: Option<&str>) -> Vec<&'static str> {
    const ZONES: &[(&str, &str)] = &[
        ("EG", "Africa/Cairo"),
        ("US", "America/Los_Angeles"),
        ("US", "America/New_York"),
        ("CN", "Asia/Shanghai"),
        ("JP", "Asia/Tokyo"),
        ("DE", "Europe/Berlin"),
        ("GB", "Europe/London"),
        ("NZ", "Pacific/Auckland"),
        ("", "UTC"),
    ];
    ZONES
        .iter()
        .filter(|(country, _)| region.is_none_or(|r| *country == r))
        .map(|&(_, name)| name)
        .collect()
}

pub(super) enum Info {
    List(&'static [&'static str]),
    Preference(String),
    NoRegion,
    Zones(Vec<&'static str>),
    Direction(&'static str),
    Week {
        first_day: i32,
        weekend: &'static [i32],
    },
}

/// Territory of a Unicode region override (GBzzzz) or subdivision
/// (GBeng). The region part is either two ASCII letters or three digits.
fn territory(value: &str) -> Option<&str> {
    let n = if value.as_bytes().first()?.is_ascii_digit() {
        3
    } else {
        2
    };
    let region = value.get(..n)?;
    (valid_region(region)
        && (1..=4).contains(&(value.len() - n))
        && !value.contains('-')
        && !matches!(region, "zz" | "xx"))
    .then_some(region)
}

/// GetRegionForSupplementalData. Extension values are lower case, while
/// the region internal slot is already canonical. Never expose a likely
/// region through getTimeZones, which reads the region slot alone. A bare
/// `rg` or `sd` key is stored with the type `true`, which is no region (not
/// `tr` + `ue`, Turkey).
fn effective_region(locale: &LocaleData) -> String {
    let keyword = |key: &str| {
        locale
            .unicode
            .get(key)
            .map(String::as_str)
            .filter(|&value| value != "true")
    };
    if let Some(region) = keyword("rg").and_then(territory) {
        return region.to_ascii_uppercase();
    }
    if let Some(region) = &locale.region {
        return region.clone();
    }
    if let Some(region) = keyword("sd").and_then(territory) {
        return region.to_ascii_uppercase();
    }
    match (locale.language.as_str(), locale.script.as_deref()) {
        ("und", Some("Arab")) => "EG",
        ("und", Some("Hebr")) => "IL",
        ("zh", Some("Hant")) => "TW",
        ("pa", Some("Arab")) => "PK",
        ("am", _) => "ET",
        ("ar", _) => "EG",
        ("az", _) => "AZ",
        ("bn", _) => "BD",
        ("de", _) => "DE",
        ("el", _) => "GR",
        ("en" | "und", _) => "US",
        ("es", _) => "ES",
        ("fa", _) => "IR",
        ("fil", _) => "PH",
        ("fr", _) => "FR",
        ("he", _) => "IL",
        ("hi" | "pa" | "sa", _) => "IN",
        ("id", _) => "ID",
        ("it", _) => "IT",
        ("ja", _) => "JP",
        ("ko", _) => "KR",
        ("ms", _) => "MY",
        ("nl", _) => "NL",
        ("pl", _) => "PL",
        ("ps", _) => "AF",
        ("pt", _) => "BR",
        ("ro", _) => "RO",
        ("ru", _) => "RU",
        ("sr", _) => "RS",
        ("sv", _) => "SE",
        ("th", _) => "TH",
        ("tr", _) => "TR",
        ("ur", _) => "PK",
        ("yi", _) => "UA",
        ("zh", _) => "CN",
        _ => "001",
    }
    .to_owned()
}

fn calendars(region: &str) -> &'static [&'static str] {
    match region {
        "AE" | "BH" | "KW" | "QA" => &[
            "gregory",
            "islamic-umalqura",
            "islamic",
            "islamic-civil",
            "islamic-tbla",
        ],
        "AF" | "IR" => &[
            "persian",
            "gregory",
            "islamic",
            "islamic-civil",
            "islamic-tbla",
        ],
        "AL" | "AZ" | "MV" | "TJ" | "TM" | "TR" | "UZ" => {
            &["gregory", "islamic-civil", "islamic-tbla"]
        }
        "BD" | "DJ" | "DZ" | "EH" | "ER" | "ID" | "IQ" | "JO" | "KM" | "LB" | "LY" | "MA"
        | "MR" | "MY" | "NE" | "OM" | "PK" | "PS" | "SD" | "SY" | "TD" | "TN" | "YE" => {
            &["gregory", "islamic", "islamic-civil", "islamic-tbla"]
        }
        "CN" | "CX" | "HK" | "MO" | "SG" => &["gregory", "chinese"],
        "EG" => &[
            "gregory",
            "coptic",
            "islamic",
            "islamic-civil",
            "islamic-tbla",
        ],
        "ET" => &["gregory", "ethiopic"],
        "IL" => &[
            "gregory",
            "hebrew",
            "islamic",
            "islamic-civil",
            "islamic-tbla",
        ],
        "IN" => &["gregory", "indian"],
        "JP" => &["gregory", "japanese"],
        "KR" => &["gregory", "dangi"],
        "SA" => &["gregory", "islamic-umalqura", "islamic", "islamic-rgsa"],
        "TH" => &["buddhist", "gregory"],
        "TW" => &["gregory", "roc", "chinese"],
        _ => &["gregory"],
    }
}

fn collations(language: &str) -> &'static [&'static str] {
    match language {
        "ar" => &["compat", "emoji", "eor"],
        "de" => &["emoji", "eor", "phonebk"],
        "bn" | "es" | "sv" => &["emoji", "eor", "trad"],
        "ja" => &["emoji", "eor", "unihan"],
        "ko" => &["emoji", "eor", "searchjl", "unihan"],
        "zh" => &["emoji", "eor", "pinyin", "stroke", "unihan", "zhuyin"],
        _ => &["emoji", "eor"],
    }
}

fn hour_cycle(language: &str, region: &str) -> &'static str {
    match (language, region) {
        // Language-specific preferences precede the territory default.
        ("fr", "CA") => "h23",
        ("en" | "ar" | "und", "001") | (_, "419") => "h12",
        (
            _,
            "AE" | "AG" | "AL" | "AR" | "AS" | "AU" | "BB" | "BD" | "BH" | "BM" | "BN" | "BO"
            | "BS" | "BT" | "CA" | "CL" | "CO" | "CR" | "CU" | "CY" | "DJ" | "DM" | "DO" | "DZ"
            | "EC" | "EG" | "EH" | "ER" | "ET" | "FJ" | "FM" | "GD" | "GH" | "GM" | "GR" | "GT"
            | "GU" | "GY" | "HK" | "HN" | "IN" | "IQ" | "JM" | "JO" | "KH" | "KI" | "KN" | "KP"
            | "KR" | "KW" | "KY" | "LB" | "LC" | "LR" | "LS" | "LY" | "MH" | "MO" | "MP" | "MR"
            | "MW" | "MX" | "MY" | "NA" | "NI" | "NZ" | "OM" | "PA" | "PE" | "PG" | "PH" | "PK"
            | "PR" | "PS" | "PW" | "PY" | "QA" | "SA" | "SB" | "SD" | "SG" | "SL" | "SO" | "SS"
            | "SV" | "SY" | "SZ" | "TC" | "TD" | "TN" | "TO" | "TT" | "TW" | "UM" | "US" | "UY"
            | "VC" | "VE" | "VG" | "VI" | "VU" | "WS" | "YE" | "ZM",
        ) => "h12",
        _ => "h23",
    }
}

fn numbering_system(locale: &LocaleData) -> &'static str {
    match (
        locale.language.as_str(),
        locale.script.as_deref(),
        locale.region.as_deref(),
    ) {
        (
            "ar",
            _,
            Some(
                "BH" | "DJ" | "EG" | "ER" | "IQ" | "JO" | "KM" | "KW" | "LB" | "MR" | "OM" | "PS"
                | "QA" | "SA" | "SD" | "SO" | "SS" | "SY" | "YE",
            ),
        ) => "arab",
        ("fa" | "ps", _, _) | ("pa", Some("Arab"), _) => "arabext",
        ("bn", _, _) => "beng",
        ("sa" | "ne" | "mr", _, _) => "deva",
        ("my", _, _) => "mymr",
        _ => "latn",
    }
}

fn direction(locale: &LocaleData) -> &'static str {
    let rtl = match locale.script.as_deref() {
        Some(script) => matches!(
            script,
            "Adlm" | "Arab" | "Hebr" | "Mand" | "Nkoo" | "Rohg" | "Samr" | "Syrc" | "Thaa" | "Yezi"
        ),
        None => matches!(
            locale.language.as_str(),
            "ar" | "ckb" | "dv" | "fa" | "he" | "ks" | "ps" | "sd" | "ug" | "ur" | "yi"
        ),
    };
    if rtl {
        "rtl"
    } else {
        "ltr"
    }
}

fn week(locale: &LocaleData, region: &str) -> Info {
    let (first, weekend): (i32, &'static [i32]) = match region {
        "AF" => (6, &[4, 5]),
        "BH" | "DZ" | "EG" | "IQ" | "JO" | "KW" | "LY" | "OM" | "QA" | "SD" | "SY" => (6, &[5, 6]),
        "DJ" => (6, &[6, 7]),
        "IL" | "SA" | "YE" => (7, &[5, 6]),
        "IN" => (7, &[7]),
        "IR" => (6, &[5]),
        "MV" => (5, &[6, 7]),
        "UG" => (1, &[7]),
        "AG" | "AS" | "BD" | "BR" | "BS" | "BT" | "BW" | "BZ" | "CA" | "CO" | "DM" | "DO"
        | "ET" | "GT" | "GU" | "HK" | "HN" | "ID" | "IS" | "JM" | "JP" | "KE" | "KH" | "KR"
        | "LA" | "MH" | "MM" | "MO" | "MT" | "MX" | "MZ" | "NI" | "NP" | "PA" | "PE" | "PH"
        | "PK" | "PR" | "PT" | "PY" | "SG" | "SV" | "TH" | "TT" | "TW" | "UM" | "US" | "VE"
        | "VI" | "WS" | "ZA" | "ZW" => (7, &[6, 7]),
        _ => (1, &[6, 7]),
    };
    let first_day = match locale.unicode.get("fw").map(String::as_str) {
        Some("mon") => 1,
        Some("tue") => 2,
        Some("wed") => 3,
        Some("thu") => 4,
        Some("fri") => 5,
        Some("sat") => 6,
        Some("sun") => 7,
        _ if locale.unicode.get("ca").is_some_and(|v| v == "iso8601") => 1,
        _ => first,
    };
    Info::Week { first_day, weekend }
}
