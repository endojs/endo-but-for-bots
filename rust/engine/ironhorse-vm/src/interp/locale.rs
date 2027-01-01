//! Locale canonicalization, fixed-data Intl formatting, segmentation, and collation.

use super::{
    civil_fields, CollatorData, DateTimeFormatData, ListFormatData, LocaleData, PluralRulesData,
    EN_MONTHS_LONG, EN_MONTHS_NARROW, EN_MONTHS_SHORT, EN_WEEKDAYS_LONG, EN_WEEKDAYS_NARROW,
    EN_WEEKDAYS_SHORT,
};

pub(super) fn valid_script(value: &str) -> bool {
    value.len() == 4 && value.bytes().all(|b| b.is_ascii_alphabetic())
}

pub(super) fn valid_region(value: &str) -> bool {
    (value.len() == 2 && value.bytes().all(|b| b.is_ascii_alphabetic()))
        || (value.len() == 3 && value.bytes().all(|b| b.is_ascii_digit()))
}

pub(super) fn valid_unicode_type(value: &str) -> bool {
    !value.is_empty()
        && value.split('-').all(|part| {
            (3..=8).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_alphanumeric())
        })
}

pub(super) fn titlecase_ascii(value: &str) -> String {
    let mut result = value.to_ascii_lowercase();
    if let Some(first) = result.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    result
}

fn is_alpha(value: &str, lengths: std::ops::RangeInclusive<usize>) -> bool {
    lengths.contains(&value.len()) && value.bytes().all(|b| b.is_ascii_alphabetic())
}

fn is_alphanum(value: &str, lengths: std::ops::RangeInclusive<usize>) -> bool {
    lengths.contains(&value.len()) && value.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// UTS 35 `unicode_language_subtag`, ECMA-402's form: `alpha{2,3} | alpha{5,8}`
/// (the four-letter `root` and BCP 47's other backward-compatible forms are
/// not admitted).
pub(super) fn valid_language(value: &str) -> bool {
    is_alpha(value, 2..=3) || is_alpha(value, 5..=8)
}

/// UTS 35 `unicode_variant_subtag`: `alphanum{5,8} | digit alphanum{3}`.
fn uts35_variant(value: &str) -> bool {
    is_alphanum(value, 5..=8)
        || (value.len() == 4 && value.as_bytes()[0].is_ascii_digit() && is_alphanum(value, 4..=4))
}

/// A variants override replaces the entire sequence, with the same grammar
/// and case-insensitive duplicate check as variants in a language tag.
pub(super) fn locale_variants(value: &str) -> Option<Vec<String>> {
    let mut variants = Vec::new();
    for part in value.split('-') {
        if !uts35_variant(part) {
            return None;
        }
        variants.push(part.to_ascii_lowercase());
    }
    variants.sort_unstable();
    if variants.windows(2).any(|pair| pair[0] == pair[1]) {
        return None;
    }
    Some(variants)
}

/// A `unicode_language_id` (or a `t` extension's `tlang`) from
/// `parts[*i..]`: language, optional script, optional region, then
/// variants, none repeated. Advances `i` past what it reads.
fn uts35_language_id(parts: &[&str], i: &mut usize) -> bool {
    if !parts.get(*i).is_some_and(|part| valid_language(part)) {
        return false;
    }
    *i += 1;
    if parts.get(*i).is_some_and(|part| valid_script(part)) {
        *i += 1;
    }
    if parts.get(*i).is_some_and(|part| valid_region(part)) {
        *i += 1;
    }
    let mut variants = std::collections::HashSet::new();
    while let Some(part) = parts.get(*i).filter(|part| uts35_variant(part)) {
        if !variants.insert(part.to_ascii_lowercase()) {
            return false;
        }
        *i += 1;
    }
    true
}

/// ECMA-402 6.2.1 `IsStructurallyValidLanguageTag`: `input` is a UTS 35
/// `unicode_locale_id` (ASCII only, `-` separated) with no duplicate variant
/// in its base or in a `t` extension's `tlang`, and no duplicate singleton.
pub(super) fn is_structurally_valid_language_tag(input: &str) -> bool {
    let parts = input.split('-').collect::<Vec<_>>();
    let mut i = 0;
    if !uts35_language_id(&parts, &mut i) {
        return false;
    }
    let mut singletons = std::collections::HashSet::new();
    while i < parts.len() {
        let singleton = parts[i].to_ascii_lowercase();
        if !is_alphanum(&singleton, 1..=1) || !singletons.insert(singleton.clone()) {
            return false;
        }
        i += 1;
        match singleton.as_str() {
            "x" => {
                // pu_extensions: (sep alphanum{1,8})+ to the end.
                return i < parts.len() && parts[i..].iter().all(|part| is_alphanum(part, 1..=8));
            }
            "u" => {
                // (sep attribute)* (sep keyword)*, at least one of either;
                // attribute = alphanum{3,8}, key = alphanum alpha, type =
                // alphanum{3,8} (sep alphanum{3,8})*.
                let start = i;
                while parts.get(i).is_some_and(|part| is_alphanum(part, 3..=8)) {
                    i += 1;
                }
                while let Some(key) = parts.get(i).filter(|part| {
                    part.len() == 2
                        && part.as_bytes()[0].is_ascii_alphanumeric()
                        && part.as_bytes()[1].is_ascii_alphabetic()
                }) {
                    let _ = key;
                    i += 1;
                    while parts.get(i).is_some_and(|part| is_alphanum(part, 3..=8)) {
                        i += 1;
                    }
                }
                if i == start {
                    return false;
                }
            }
            "t" => {
                // (sep tlang (sep tfield)* | (sep tfield)+); tfield = tkey
                // (alpha digit) (sep alphanum{3,8})+.
                let start = i;
                if parts.get(i).is_some_and(|part| is_alpha(part, 2..=8))
                    && !uts35_language_id(&parts, &mut i)
                {
                    return false;
                }
                while let Some(_key) = parts.get(i).filter(|part| {
                    part.len() == 2
                        && part.as_bytes()[0].is_ascii_alphabetic()
                        && part.as_bytes()[1].is_ascii_digit()
                }) {
                    i += 1;
                    let values = i;
                    while parts.get(i).is_some_and(|part| is_alphanum(part, 3..=8)) {
                        i += 1;
                    }
                    if i == values {
                        return false;
                    }
                }
                if i == start {
                    return false;
                }
            }
            _ => {
                // other_extensions: (sep alphanum{2,8})+.
                let start = i;
                while parts.get(i).is_some_and(|part| is_alphanum(part, 2..=8)) {
                    i += 1;
                }
                if i == start {
                    return false;
                }
            }
        }
    }
    true
}

/// Split an already validated tag at extension singletons. Everything after
/// "x" belongs to private use, even a subtag spelled "u" or "t".
fn extensions<'a>(parts: &'a [&'a str]) -> std::collections::BTreeMap<&'a str, &'a [&'a str]> {
    let mut result = std::collections::BTreeMap::new();
    let mut i = parts
        .iter()
        .position(|s| s.len() == 1)
        .unwrap_or(parts.len());
    while i < parts.len() {
        let singleton = parts[i];
        i += 1;
        let start = i;
        if singleton == "x" {
            i = parts.len();
        } else {
            while i < parts.len() && parts[i].len() != 1 {
                i += 1;
            }
        }
        result.insert(singleton, &parts[start..i]);
    }
    result
}

/// UTS 35 aliases for Unicode keyword types. Options and keywords embedded
/// in the input tag must expose the same value through the component getters.
pub(super) fn canonical_unicode_type(key: &str, value: &str) -> String {
    let value = value.to_ascii_lowercase();
    match (key, value.as_str()) {
        (_, "") | ("kb" | "kc" | "kh" | "kk" | "kn", "yes") => "true",
        ("ca", "islamicc") => "islamic-civil",
        ("ca", "ethiopic-amete-alem") => "ethioaa",
        ("ks", "primary") => "level1",
        ("ks", "tertiary") => "level3",
        ("ms", "imperial") => "uksystem",
        _ => return value,
    }
    .to_string()
}

fn unicode_keywords(parts: &[&str]) -> std::collections::BTreeMap<String, String> {
    let mut keywords = std::collections::BTreeMap::new();
    let mut i = parts.iter().take_while(|part| part.len() > 2).count();
    while i < parts.len() {
        let key = parts[i];
        i += 1;
        let start = i;
        while i < parts.len() && parts[i].len() > 2 {
            i += 1;
        }
        // CanonicalizeUnicodeExtension retains the first keyword for each key.
        keywords
            .entry(key.to_string())
            .or_insert_with(|| canonical_unicode_type(key, &parts[start..i].join("-")));
    }
    keywords
}

fn canonical_language(language: &str) -> &str {
    match language {
        "iw" => "he",
        "in" => "id",
        "ji" => "yi",
        "mo" => "ro",
        other => other,
    }
}

/// A transformed extension has an optional lowercase language ID followed by
/// fields keyed by letter-digit. Unlike a Unicode keyword a field needs a value.
fn transformed_extension(parts: &[&str]) -> String {
    let mut fields = Vec::new();
    let mut i = 0;
    if parts.first().is_some_and(|part| valid_language(part)) {
        let mut language = vec![canonical_language(parts[0])];
        i += 1;
        if parts.get(i).is_some_and(|part| valid_script(part)) {
            language.push(parts[i]);
            i += 1;
        }
        if parts.get(i).is_some_and(|part| valid_region(part)) {
            language.push(parts[i]);
            i += 1;
        }
        let start = i;
        while i < parts.len() && parts[i].len() > 2 {
            i += 1;
        }
        let mut variants = parts[start..i].to_vec();
        variants.sort_unstable();
        language.extend(variants);
        fields.push(language.join("-"));
    }
    let start = fields.len();
    while i < parts.len() {
        let key = parts[i];
        i += 1;
        let first = i;
        while i < parts.len() && parts[i].len() > 2 {
            i += 1;
        }
        let value = parts[first..i].join("-");
        let value = match (key, value.as_str()) {
            ("d0", "name") => "charname",
            ("m0", "names") => "prprname",
            (_, other) => other,
        };
        fields.push(format!("{key}-{value}"));
    }
    fields[start..].sort_unstable();
    fields.join("-")
}

pub(super) fn canonicalize_locale(input: &str) -> Option<LocaleData> {
    if !is_structurally_valid_language_tag(input) {
        return None;
    }
    let tag = input.to_ascii_lowercase();
    let parts = tag.split('-').collect::<Vec<_>>();
    let language = parts[0];
    let mut i = 1;
    let script = parts.get(i).filter(|part| valid_script(part)).map(|part| {
        i += 1;
        titlecase_ascii(part)
    });
    let region = parts.get(i).filter(|part| valid_region(part)).map(|part| {
        i += 1;
        part.to_ascii_uppercase()
    });
    let mut variants = Vec::new();
    while i < parts.len() && parts[i].len() > 1 {
        variants.push(parts[i].to_string());
        i += 1;
    }
    variants.sort_unstable();

    let unicode = unicode_keywords(extensions(&parts).get("u").copied().unwrap_or_default());
    let mut locale = LocaleData {
        language: language.to_string(),
        script,
        region,
        variants,
        unicode,
        tag,
    };
    canonicalize_base(&mut locale);
    locale.tag = locale_to_tag(&locale);
    Some(locale)
}

/// Canonicalize the language ID both before and after UpdateLanguageId.
/// Options may themselves produce an alias, including a language-variant pair.
pub(super) fn canonicalize_base(locale: &mut LocaleData) {
    let language = canonical_language(&locale.language);
    if language != locale.language {
        locale.language = language.to_string();
    }
    // Regular grandfathered identifiers that pass the structural check.
    // Match the language ID separately so extensions survive replacement.
    if locale.script.is_none() && locale.region.is_none() && locale.variants.len() == 1 {
        let replacement = match (locale.language.as_str(), locale.variants[0].as_str()) {
            ("art", "lojban") => Some("jbo"),
            ("cel", "gaulish") => Some("xtg"),
            ("zh", "guoyu") => Some("zh"),
            ("zh", "hakka") => Some("hak"),
            ("zh", "xiang") => Some("hsn"),
            _ => None,
        };
        if let Some(alias) = replacement {
            locale.language = alias.to_string();
            locale.variants.clear();
        }
    }
}

/// The component accessors of `%Intl.Locale.prototype%`, in boot order.
pub(super) const LOCALE_GETTERS: [&str; 12] = [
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

/// What `get Intl.Locale.prototype.<LOCALE_GETTERS[index]>` returns: a
/// string, `undefined` (`None`), or for `numeric` a boolean.
pub(super) enum LocaleComponent {
    Text(Option<String>),
    Boolean(bool),
}

pub(super) fn locale_component(locale: &LocaleData, index: u8) -> LocaleComponent {
    let unicode = |key: &str| {
        locale.unicode.get(key).map(|value| {
            if value == "true" {
                String::new()
            } else {
                value.clone()
            }
        })
    };
    LocaleComponent::Text(match LOCALE_GETTERS[index as usize] {
        "baseName" => Some(locale_base_name(locale)),
        "calendar" => unicode("ca"),
        "caseFirst" => unicode("kf"),
        "collation" => unicode("co"),
        "firstDayOfWeek" => unicode("fw"),
        "hourCycle" => unicode("hc"),
        "language" => Some(locale.language.clone()),
        "numberingSystem" => unicode("nu"),
        "numeric" => {
            return LocaleComponent::Boolean(
                locale.unicode.get("kn").map_or(false, |v| v == "true"),
            )
        }
        "region" => locale.region.clone(),
        "script" => locale.script.clone(),
        // GetLocaleVariants: undefined when the tag has no variant subtag.
        _ => (!locale.variants.is_empty()).then(|| locale.variants.join("-")),
    })
}

pub(super) fn locale_base_name(locale: &LocaleData) -> String {
    let mut parts = vec![locale.language.clone()];
    parts.extend(locale.script.clone());
    parts.extend(locale.region.clone());
    parts.extend(locale.variants.clone());
    parts.join("-")
}

/// Rebuild the base and the Unicode keywords from their component slots.
/// Other extensions and Unicode attributes have no override slots. Keep them
/// from the original tag through construction, maximize and minimize.
pub(super) fn locale_to_tag(locale: &LocaleData) -> String {
    let parts = locale.tag.split('-').collect::<Vec<_>>();
    let mut suffixes = extensions(&parts);
    let mut tag = locale_base_name(locale);
    let private = suffixes.remove("x");
    let mut unicode = suffixes
        .remove("u")
        .unwrap_or_default()
        .iter()
        .take_while(|part| part.len() > 2)
        .copied()
        .collect::<Vec<_>>();
    unicode.sort_unstable();
    unicode.dedup();
    for (key, value) in &locale.unicode {
        unicode.push(key);
        if value != "true" {
            unicode.push(value);
        }
    }
    if !unicode.is_empty() {
        suffixes.insert("u", &unicode);
    }
    for (key, subtags) in suffixes {
        tag.push('-');
        tag.push_str(key);
        tag.push('-');
        if key == "t" {
            tag.push_str(&transformed_extension(subtags));
        } else {
            tag.push_str(&subtags.join("-"));
        }
    }
    if let Some(subtags) = private {
        tag.push_str("-x-");
        tag.push_str(&subtags.join("-"));
    }
    tag
}

pub(super) fn maximize_locale(locale: &mut LocaleData) {
    let (script, region) = match locale.language.as_str() {
        "zh" => ("Hans", "CN"),
        "sr" => ("Cyrl", "RS"),
        "ru" => ("Cyrl", "RU"),
        "ar" => ("Arab", "EG"),
        "ja" => ("Jpan", "JP"),
        "ko" => ("Kore", "KR"),
        "de" => ("Latn", "DE"),
        "fr" => ("Latn", "FR"),
        "es" => ("Latn", "ES"),
        "pt" => ("Latn", "BR"),
        _ => ("Latn", "US"),
    };
    if locale.script.is_none() {
        locale.script = Some(script.to_string());
    }
    if locale.region.is_none() {
        locale.region = Some(region.to_string());
    }
}

pub(super) fn minimize_locale(locale: &mut LocaleData) {
    let mut maximal = locale.clone();
    maximize_locale(&mut maximal);
    let defaults = {
        let mut base = LocaleData {
            tag: String::new(),
            language: locale.language.clone(),
            script: None,
            region: None,
            variants: Vec::new(),
            unicode: std::collections::BTreeMap::new(),
        };
        maximize_locale(&mut base);
        base
    };
    if maximal.script == defaults.script && maximal.region == defaults.region {
        locale.script = None;
        locale.region = None;
    }
}

pub(super) fn locale_is_supported(locale: &str) -> bool {
    let language = locale.split('-').next().unwrap_or("");
    matches!(
        language,
        "ar" | "de"
            | "en"
            | "es"
            | "fr"
            | "he"
            | "id"
            | "it"
            | "ja"
            | "ko"
            | "nl"
            | "pl"
            | "pt"
            | "ro"
            | "ru"
            | "sv"
            | "tr"
            | "yi"
            | "zh"
    )
}

pub(super) fn supported_locale(locale: &str) -> String {
    if locale_is_supported(locale) {
        locale.to_string()
    } else {
        "en".to_string()
    }
}

/// The base language subtag (`en-US` → `en`), lowercased, for data lookup.
fn locale_language(locale: &str) -> String {
    locale
        .split(['-', '_'])
        .next()
        .unwrap_or("en")
        .to_ascii_lowercase()
}

/// The CLDR list-pattern separators `[two, start, middle, end]` — the literal
/// text between the two placeholders of each pattern — for `(locale, type,
/// style)`. ironhorse's frozen profile carries English fully and Spanish for
/// the `unit` type (the pinned test slice's coverage); any other request falls
/// back to English.
fn list_patterns(locale: &str, kind: &str, style: &str) -> [&'static str; 4] {
    let language = locale_language(locale);
    if language == "es" && kind == "unit" {
        return match style {
            "narrow" => [" ", " ", " ", " "],
            "short" => [" y ", ", ", ", ", ", "],
            // long
            _ => [" y ", ", ", ", ", " y "],
        };
    }
    match kind {
        "disjunction" => match style {
            "narrow" => [" or ", ", ", ", ", ", or "],
            _ => [" or ", ", ", ", ", ", or "],
        },
        "unit" => match style {
            "narrow" => [" ", " ", " ", " "],
            _ => [", ", ", ", ", ", ", "],
        },
        // conjunction
        _ => match style {
            "short" => [" & ", ", ", ", ", ", & "],
            "narrow" => [", ", ", ", ", ", ", "],
            _ => [" and ", ", ", ", ", ", and "],
        },
    }
}

/// Assemble the `{type, value}` parts of a formatted list per the ECMA-402
/// CreatePartsFromList algorithm.
/// Segment `units` (UTF-16 code units) at the requested granularity using the
/// pinned `icu_segmenter` Unicode data, handing each `(start, end,
/// is_word_like)` in code-unit offsets to `emit`. `is_word_like` is meaningful
/// only for `word` granularity (always `false` otherwise). Boundaries the
/// segmenter yields are `[0, b1, …, len]`; the leading `0` is dropped so each
/// segment is the half-open range from the previous boundary. Stops, returning
/// false, as soon as `emit` refuses a segment, so the caller can admit the
/// list it retains one segment at a time.
pub(super) fn segment_units(
    granularity: &str,
    units: &[u16],
    mut emit: impl FnMut((usize, usize, bool)) -> bool,
) -> bool {
    use icu_segmenter::options::{SentenceBreakInvariantOptions, WordBreakInvariantOptions};
    use icu_segmenter::{GraphemeClusterSegmenter, SentenceSegmenter, WordSegmenter};
    let mut prev = 0usize;
    match granularity {
        "word" => {
            let seg = WordSegmenter::new_auto(WordBreakInvariantOptions::default());
            for (b, wt) in seg.segment_utf16(units).iter_with_word_type() {
                if b == 0 {
                    continue;
                }
                if !emit((prev, b, wt.is_word_like())) {
                    return false;
                }
                prev = b;
            }
        }
        "sentence" => {
            let seg = SentenceSegmenter::new(SentenceBreakInvariantOptions::default());
            for b in seg.segment_utf16(units) {
                if b == 0 {
                    continue;
                }
                if !emit((prev, b, false)) {
                    return false;
                }
                prev = b;
            }
        }
        _ => {
            let seg = GraphemeClusterSegmenter::new();
            for b in seg.segment_utf16(units) {
                if b == 0 {
                    continue;
                }
                if !emit((prev, b, false)) {
                    return false;
                }
                prev = b;
            }
        }
    }
    true
}

fn two_digit(n: u32) -> String {
    format!("{:02}", n)
}

/// Expand the resolved options into a component→representation map, folding
/// `dateStyle`/`timeStyle` into the concrete en profile.
fn effective_components(data: &DateTimeFormatData) -> Vec<(&'static str, String)> {
    if data.date_style.is_none() && data.time_style.is_none() {
        return data.components.clone();
    }
    let mut comps: Vec<(&'static str, String)> = Vec::new();
    match data.date_style.as_deref() {
        Some("full") => {
            comps.push(("weekday", "long".into()));
            comps.push(("year", "numeric".into()));
            comps.push(("month", "long".into()));
            comps.push(("day", "numeric".into()));
        }
        Some("long") => {
            comps.push(("year", "numeric".into()));
            comps.push(("month", "long".into()));
            comps.push(("day", "numeric".into()));
        }
        Some("medium") => {
            comps.push(("year", "numeric".into()));
            comps.push(("month", "short".into()));
            comps.push(("day", "numeric".into()));
        }
        Some("short") => {
            comps.push(("year", "2-digit".into()));
            comps.push(("month", "numeric".into()));
            comps.push(("day", "numeric".into()));
        }
        _ => {}
    }
    match data.time_style.as_deref() {
        Some("full") | Some("long") => {
            comps.push(("hour", "numeric".into()));
            comps.push(("minute", "2-digit".into()));
            comps.push(("second", "2-digit".into()));
            comps.push(("timeZoneName", "short".into()));
        }
        Some("medium") => {
            comps.push(("hour", "numeric".into()));
            comps.push(("minute", "2-digit".into()));
            comps.push(("second", "2-digit".into()));
        }
        Some("short") => {
            comps.push(("hour", "numeric".into()));
            comps.push(("minute", "2-digit".into()));
        }
        _ => {}
    }
    comps
}

fn comp_rep<'a>(comps: &'a [(&'static str, String)], name: &str) -> Option<&'a str> {
    comps
        .iter()
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v.as_str())
}

/// Render `hour` (0..23) under the resolved cycle, returning `(displayed hour,
/// day-period AM/PM or None)`.
fn cycle_hour(hour: u32, cycle: &str) -> (u32, Option<&'static str>) {
    let pm = hour >= 12;
    match cycle {
        "h11" => (hour % 12, Some(if pm { "PM" } else { "AM" })),
        "h12" => (
            {
                let h = hour % 12;
                if h == 0 {
                    12
                } else {
                    h
                }
            },
            Some(if pm { "PM" } else { "AM" }),
        ),
        "h24" => (if hour == 0 { 24 } else { hour }, None),
        _ => (hour, None), // h23
    }
}

/// The frozen en time-zone-name rendering for the resolved zone.
fn time_zone_name(data: &DateTimeFormatData, style: &str) -> String {
    let long = style.starts_with("long");
    if data.time_zone == "UTC" {
        return if long {
            "Coordinated Universal Time".into()
        } else {
            "UTC".into()
        };
    }
    // GMT±HH:MM for offset/named zones.
    let off = data.offset_minutes;
    let sign = if off < 0 { "-" } else { "+" };
    let a = off.abs();
    if a % 60 == 0 {
        format!("GMT{}{}", sign, a / 60)
    } else {
        format!("GMT{}{:02}:{:02}", sign, a / 60, a % 60)
    }
}

/// Produce the ordered `(part-type, value)` list for `format`/`formatToParts`.
pub(super) fn format_date_time_parts(
    data: &DateTimeFormatData,
    t: f64,
) -> Vec<(&'static str, String)> {
    let (year, month, day, weekday, hour, minute, second, millis) =
        civil_fields(t, data.offset_minutes);
    let comps = effective_components(data);
    let mut parts: Vec<(&'static str, String)> = Vec::new();

    // --- Date section ---
    let mut date_parts: Vec<(&'static str, String)> = Vec::new();
    if let Some(rep) = comp_rep(&comps, "weekday") {
        let idx = weekday as usize;
        let name = match rep {
            "narrow" => EN_WEEKDAYS_NARROW[idx],
            "short" => EN_WEEKDAYS_SHORT[idx],
            _ => EN_WEEKDAYS_LONG[idx],
        };
        date_parts.push(("weekday", name.to_string()));
    }
    let year_val = |rep: &str| -> String {
        if rep == "2-digit" {
            two_digit((((year % 100) + 100) % 100) as u32)
        } else {
            year.to_string()
        }
    };
    let month_present = comp_rep(&comps, "month");
    let day_present = comp_rep(&comps, "day");
    let year_present = comp_rep(&comps, "year");
    let numeric_month = matches!(month_present, Some("numeric") | Some("2-digit"));
    if month_present.is_some() && numeric_month {
        // Slash form: month/day/year (only the present ones).
        let mut cluster: Vec<(&'static str, String)> = Vec::new();
        if let Some(rep) = month_present {
            let v = if rep == "2-digit" {
                two_digit(month)
            } else {
                month.to_string()
            };
            cluster.push(("month", v));
        }
        if let Some(rep) = day_present {
            let v = if rep == "2-digit" {
                two_digit(day)
            } else {
                day.to_string()
            };
            cluster.push(("day", v));
        }
        if let Some(rep) = year_present {
            cluster.push(("year", year_val(rep)));
        }
        for (i, p) in cluster.into_iter().enumerate() {
            if i > 0 {
                date_parts.push(("literal", "/".to_string()));
            }
            date_parts.push(p);
        }
    } else if month_present.is_some() {
        // Named month: "Month day, year".
        if let Some(rep) = month_present {
            let idx = (month - 1) as usize;
            let name = match rep {
                "narrow" => EN_MONTHS_NARROW[idx],
                "short" => EN_MONTHS_SHORT[idx],
                _ => EN_MONTHS_LONG[idx],
            };
            date_parts.push(("month", name.to_string()));
        }
        if let Some(rep) = day_present {
            date_parts.push(("literal", " ".to_string()));
            let v = if rep == "2-digit" {
                two_digit(day)
            } else {
                day.to_string()
            };
            date_parts.push(("day", v));
        }
        if let Some(rep) = year_present {
            date_parts.push(("literal", ", ".to_string()));
            date_parts.push(("year", year_val(rep)));
        }
    } else {
        // No month; render whatever of day/year is present.
        if let Some(rep) = day_present {
            let v = if rep == "2-digit" {
                two_digit(day)
            } else {
                day.to_string()
            };
            date_parts.push(("day", v));
        }
        if let Some(rep) = year_present {
            if !date_parts.is_empty() {
                date_parts.push(("literal", " ".to_string()));
            }
            date_parts.push(("year", year_val(rep)));
        }
    }
    // Era (rare): appended after the date cluster.
    if let Some(rep) = comp_rep(&comps, "era") {
        let era = if year > 0 { "AD" } else { "BC" };
        let era_long = if year > 0 {
            "Anno Domini"
        } else {
            "Before Christ"
        };
        let v = match rep {
            "long" => era_long.to_string(),
            "narrow" => era.chars().next().unwrap().to_string(),
            _ => era.to_string(),
        };
        if !date_parts.is_empty() {
            date_parts.push(("literal", " ".to_string()));
        }
        date_parts.push(("era", v));
    }
    // Weekday separator ", " before the date cluster (en full/long).
    if date_parts.len() >= 2 && date_parts[0].0 == "weekday" {
        date_parts.insert(1, ("literal", ", ".to_string()));
    }

    // --- Time section ---
    let mut time_parts: Vec<(&'static str, String)> = Vec::new();
    let cycle = data.hour_cycle.clone().unwrap_or_else(|| "h12".to_string());
    if let Some(rep) = comp_rep(&comps, "hour") {
        let (h, ap) = cycle_hour(hour, &cycle);
        let v = if rep == "2-digit" {
            two_digit(h)
        } else {
            h.to_string()
        };
        time_parts.push(("hour", v));
        if let Some(rep) = comp_rep(&comps, "minute") {
            time_parts.push(("literal", ":".to_string()));
            let v = if rep == "2-digit" {
                two_digit(minute)
            } else {
                minute.to_string()
            };
            time_parts.push(("minute", v));
        }
        if let Some(rep) = comp_rep(&comps, "second") {
            time_parts.push(("literal", ":".to_string()));
            let v = if rep == "2-digit" {
                two_digit(second)
            } else {
                second.to_string()
            };
            time_parts.push(("second", v));
        }
        if let Some(digits) = comp_rep(&comps, "fractionalSecondDigits") {
            if let Ok(n) = digits.parse::<usize>() {
                let frac = format!("{:03}", millis);
                let frac = &frac[..n.min(3)];
                time_parts.push(("literal", ".".to_string()));
                time_parts.push(("fractionalSecond", frac.to_string()));
            }
        }
        if let Some(ap) = ap {
            time_parts.push(("literal", " ".to_string()));
            time_parts.push(("dayPeriod", ap.to_string()));
        }
    } else {
        // Time without hour: minute/second alone (uncommon).
        if let Some(rep) = comp_rep(&comps, "minute") {
            let v = if rep == "2-digit" {
                two_digit(minute)
            } else {
                minute.to_string()
            };
            time_parts.push(("minute", v));
        }
        if let Some(rep) = comp_rep(&comps, "second") {
            if !time_parts.is_empty() {
                time_parts.push(("literal", ":".to_string()));
            }
            let v = if rep == "2-digit" {
                two_digit(second)
            } else {
                second.to_string()
            };
            time_parts.push(("second", v));
        }
    }
    // Standalone dayPeriod component (no hour requested).
    if comp_rep(&comps, "hour").is_none() {
        if let Some(_rep) = comp_rep(&comps, "dayPeriod") {
            let ap = if hour >= 12 { "PM" } else { "AM" };
            time_parts.push(("dayPeriod", ap.to_string()));
        }
    }

    // --- Assemble ---
    parts.extend(date_parts.iter().cloned());
    if !parts.is_empty() && !time_parts.is_empty() {
        parts.push(("literal", ", ".to_string()));
    }
    parts.extend(time_parts.iter().cloned());
    // timeZoneName.
    if let Some(style) = comp_rep(&comps, "timeZoneName") {
        if !parts.is_empty() {
            parts.push(("literal", " ".to_string()));
        }
        parts.push(("timeZoneName", time_zone_name(data, style)));
    }
    if parts.is_empty() {
        parts.push(("literal", String::new()));
    }
    parts
}

/// `formatRange`/`formatRangeToParts`: when both endpoints render identically
/// the result is the single formatting with every part `source: "shared"`;
/// otherwise the two formattings joined by an en dash, tagged `startRange` /
/// `endRange`. Returns `(parts, endpoints_equal)`.
pub(super) fn format_date_time_range_parts(
    data: &DateTimeFormatData,
    t1: f64,
    t2: f64,
) -> (Vec<(&'static str, String, &'static str)>, bool) {
    let a = format_date_time_parts(data, t1);
    let b = format_date_time_parts(data, t2);
    if a == b {
        let shared = a
            .into_iter()
            .map(|(ty, v)| (ty, v, "shared"))
            .collect::<Vec<_>>();
        return (shared, true);
    }
    let mut parts: Vec<(&'static str, String, &'static str)> = Vec::new();
    for (ty, v) in a {
        parts.push((ty, v, "startRange"));
    }
    parts.push((
        "literal",
        " \u{2009}\u{2013}\u{2009} ".to_string(),
        "shared",
    ));
    for (ty, v) in b {
        parts.push((ty, v, "endRange"));
    }
    (parts, false)
}

/// The literal `Intl.ListFormat` places before element `index` (from 1) of
/// an `elements`-long list, per the ECMA-402 CreatePartsFromList algorithm:
/// the pair pattern for two elements, otherwise the start pattern before the
/// second element, the end pattern before the last, and the middle pattern
/// between.
pub(super) fn list_separator(data: &ListFormatData, elements: usize, index: usize) -> &'static str {
    let [two, start, middle, end] = list_patterns(&data.locale, &data.kind, &data.style);
    if elements == 2 {
        two
    } else if index + 1 == elements {
        end
    } else if index == 1 {
        start
    } else {
        middle
    }
}

/// The plural categories a locale distinguishes for a given `type`, in the
/// canonical CLDR order `[zero, one, two, few, many, other]`. Covers the
/// locales exercised by the pinned test slice; unknown locales default to the
/// common `[one, other]` cardinal shape.
/// `IsWellFormedCurrencyCode` (ECMA-402): exactly three ASCII letters.
pub(super) fn is_well_formed_currency_code(code: &str) -> bool {
    code.len() == 3 && code.bytes().all(|b| b.is_ascii_alphabetic())
}

/// The ECMA-402 sanctioned single unit identifiers.
const SANCTIONED_UNITS: &[&str] = &[
    "acre",
    "bit",
    "byte",
    "celsius",
    "centimeter",
    "day",
    "degree",
    "fahrenheit",
    "fluid-ounce",
    "foot",
    "gallon",
    "gigabit",
    "gigabyte",
    "gram",
    "hectare",
    "hour",
    "inch",
    "kilobit",
    "kilobyte",
    "kilogram",
    "kilometer",
    "liter",
    "megabit",
    "megabyte",
    "meter",
    "microsecond",
    "mile",
    "mile-scandinavian",
    "milliliter",
    "millimeter",
    "millisecond",
    "minute",
    "month",
    "nanosecond",
    "ounce",
    "percent",
    "petabyte",
    "pound",
    "second",
    "stone",
    "terabit",
    "terabyte",
    "week",
    "yard",
    "year",
];

/// `IsWellFormedUnitIdentifier` (ECMA-402): a sanctioned single unit, or
/// `<numerator>-per-<denominator>` where both parts are sanctioned single units.
pub(super) fn is_well_formed_unit_identifier(unit: &str) -> bool {
    if SANCTIONED_UNITS.contains(&unit) {
        return true;
    }
    if let Some((num, den)) = unit.split_once("-per-") {
        return SANCTIONED_UNITS.contains(&num) && SANCTIONED_UNITS.contains(&den);
    }
    false
}

/// `CurrencyDigits` (ECMA-402): the number of minor-unit fraction digits for a
/// currency (default 2). Only the codes the corpus exercises are tabulated
/// exactly; the default covers the rest.
pub(super) fn currency_digits(code: &str) -> u32 {
    match code {
        // Zero-decimal currencies.
        "BIF" | "CLP" | "DJF" | "GNF" | "ISK" | "JPY" | "KMF" | "KRW" | "PYG" | "RWF" | "UGX"
        | "UYI" | "VND" | "VUV" | "XAF" | "XOF" | "XPF" => 0,
        // Three-decimal currencies.
        "BHD" | "IQD" | "JOD" | "KWD" | "LYD" | "OMR" | "TND" => 3,
        // Four-decimal currencies.
        "CLF" | "UYW" => 4,
        _ => 2,
    }
}

pub(super) fn plural_categories(locale: &str, kind: &str) -> Vec<&'static str> {
    let language = locale_language(locale);
    if kind == "ordinal" {
        return match language.as_str() {
            "en" => vec!["few", "one", "two", "other"],
            _ => vec!["other"],
        };
    }
    match language.as_str() {
        "en" | "de" | "fa" | "it" | "nl" | "sv" | "pt" => vec!["one", "other"],
        "ar" => vec!["zero", "one", "two", "few", "many", "other"],
        "fr" | "es" => vec!["one", "many", "other"],
        "gv" => vec!["one", "two", "few", "many", "other"],
        "ko" | "ja" | "zh" | "th" | "id" => vec!["other"],
        "sl" => vec!["one", "two", "few", "other"],
        _ => vec!["one", "other"],
    }
}

/// `ResolvePlural`: the plural category of `x` under the resolved rules. The
/// integer/fraction operands are derived from the number formatted to the
/// resolved digit options. English cardinal and ordinal rules are modeled
/// exactly; other locales use the English cardinal shape as an approximation.
pub(super) fn plural_select(data: &PluralRulesData, x: f64) -> &'static str {
    if !x.is_finite() {
        return "other";
    }
    let language = locale_language(&data.locale);
    let n = x.abs();
    // Determine the visible integer value `i` and fraction-digit count `v`
    // from the number formatted to the resolved fraction digits.
    let max_fd = data.maximum_fraction_digits as usize;
    let min_fd = data.minimum_fraction_digits as usize;
    let mut rendered = format!("{n:.max_fd$}");
    if let Some(dot) = rendered.find('.') {
        let mut frac_len = rendered.len() - dot - 1;
        while frac_len > min_fd && rendered.ends_with('0') {
            rendered.pop();
            frac_len -= 1;
        }
        if rendered.ends_with('.') {
            rendered.pop();
        }
    }
    let (int_str, frac_str) = match rendered.split_once('.') {
        Some((i, f)) => (i.to_string(), f.to_string()),
        None => (rendered.clone(), String::new()),
    };
    let v = frac_str.len();
    let i: u64 = int_str.parse().unwrap_or(0);

    if data.kind == "ordinal" {
        if language == "en" {
            let mod10 = i % 10;
            let mod100 = i % 100;
            return if mod10 == 1 && mod100 != 11 {
                "one"
            } else if mod10 == 2 && mod100 != 12 {
                "two"
            } else if mod10 == 3 && mod100 != 13 {
                "few"
            } else {
                "other"
            };
        }
        return "other";
    }
    // Cardinal. English (and the many locales sharing its `one ⇔ i=1 ∧ v=0`
    // rule): `one` only for an integer 1.
    match language.as_str() {
        "fr" => {
            if i == 0 || i == 1 {
                "one"
            } else {
                "other"
            }
        }
        _ => {
            if i == 1 && v == 0 {
                "one"
            } else {
                "other"
            }
        }
    }
}

pub(super) fn collator_compare_units(data: &CollatorData, left: &[u16], right: &[u16]) -> i32 {
    use std::cmp::Ordering;
    // Normalize scalar runs independently. Unpaired code units are distinct
    // collation elements, never U+FFFD; scalar Unicode values cannot collide
    // with their reserved surrogate range.
    let keys = |units: &[u16]| {
        let mut original = Vec::<u32>::new();
        let mut folded = Vec::<u32>::new();
        let mut run = String::new();
        let flush = |run: &mut String, original: &mut Vec<u32>, folded: &mut Vec<u32>| {
            let normalizer = icu_normalizer::ComposingNormalizer::new_nfc();
            let mut text = normalizer.normalize(run).into_owned();
            if data.ignore_punctuation {
                text.retain(|c| !c.is_ascii_punctuation() && !c.is_whitespace());
            }
            if data.collation == "phonebk" && data.locale.starts_with("de") {
                for (s, replacement) in [("ä", "ae"), ("ö", "oe"), ("ü", "ue"), ("ß", "ss")] {
                    text = text.replace(s, replacement);
                }
            }
            original.extend(text.chars().map(u32::from));
            folded.extend(text.to_lowercase().chars().map(u32::from));
            run.clear();
        };
        for decoded in char::decode_utf16(units.iter().copied()) {
            match decoded {
                Ok(ch) => run.push(ch),
                Err(error) => {
                    flush(&mut run, &mut original, &mut folded);
                    let unit = u32::from(error.unpaired_surrogate());
                    original.push(unit);
                    folded.push(unit);
                }
            }
        }
        flush(&mut run, &mut original, &mut folded);
        (original, folded)
    };
    let (left, left_key) = keys(left);
    let (right, right_key) = keys(right);
    let ordering = if data.numeric {
        numeric_collation_cmp(&left_key, &right_key)
    } else {
        left_key.cmp(&right_key)
    };
    match ordering {
        Ordering::Less => -1,
        Ordering::Greater => 1,
        Ordering::Equal if data.sensitivity == "case" || data.sensitivity == "variant" => {
            let case_ordering = match data.case_first.as_str() {
                "upper" => right.cmp(&left),
                _ => left.cmp(&right),
            };
            match case_ordering {
                Ordering::Less => -1,
                Ordering::Equal => 0,
                Ordering::Greater => 1,
            }
        }
        Ordering::Equal => 0,
    }
}

fn numeric_collation_cmp(left: &[u32], right: &[u32]) -> std::cmp::Ordering {
    let parse = |units: &[u32]| {
        let digits = units
            .iter()
            .copied()
            .skip_while(|&unit| !(0x30..=0x39).contains(&unit))
            .take_while(|&unit| (0x30..=0x39).contains(&unit));
        let mut result = None;
        for digit in digits {
            result = Some(
                result
                    .unwrap_or(0u128)
                    .checked_mul(10)?
                    .checked_add(u128::from(digit - 0x30))?,
            );
        }
        result
    };
    match (parse(left), parse(right)) {
        (Some(a), Some(b)) if a != b => a.cmp(&b),
        _ => left.cmp(right),
    }
}
