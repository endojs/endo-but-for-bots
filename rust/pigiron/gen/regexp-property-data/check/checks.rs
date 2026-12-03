#![forbid(unsafe_code)]

use pigiron_regexp_property_data::{PropertyId, contains, ranges, resolve_lone, resolve_pair};
use std::{
    collections::{BTreeMap, HashSet},
    fmt::Write,
};

const LAST: u32 = 0x10ffff;

#[derive(Clone, Copy)]
enum Family {
    Binary,
    Category,
    Script,
    Extensions,
}

impl Family {
    fn spellings(self) -> &'static str {
        match self {
            Self::Binary => BINARY,
            Self::Category => CATEGORY,
            Self::Script | Self::Extensions => SCRIPT,
        }
    }

    fn get(self, value: &str) -> Option<PropertyId> {
        match self {
            Self::Binary => lone(value),
            Self::Category => pair("gc", value),
            Self::Script => pair("sc", value),
            Self::Extensions => pair("scx", value),
        }
    }

    fn pairs(self) -> &'static [&'static str] {
        match self {
            Self::Binary => &[],
            Self::Category => &["gc", "General_Category"],
            Self::Script => &["sc", "Script"],
            Self::Extensions => &["scx", "Script_Extensions"],
        }
    }
}

const FAMILIES: [Family; 4] = [
    Family::Binary,
    Family::Category,
    Family::Script,
    Family::Extensions,
];

fn lone(value: &str) -> Option<PropertyId> {
    resolve_lone(&value.encode_utf16().collect::<Vec<_>>())
}

fn pair(name: &str, value: &str) -> Option<PropertyId> {
    resolve_pair(
        &name.encode_utf16().collect::<Vec<_>>(),
        &value.encode_utf16().collect::<Vec<_>>(),
    )
}

fn rows(
    family: Family,
) -> impl Iterator<Item = (&'static str, impl Iterator<Item = &'static str>)> {
    family.spellings().lines().map(|line| {
        let mut row = line.split_ascii_whitespace();
        let key = row.next().expect("each independent row has a key");
        (key, std::iter::once(key).chain(row))
    })
}

fn digest(text: &str) -> String {
    sha256::sha256(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

const ALIAS_SHA256: [&str; 4] = [
    "95dee8f00be5b1f9bda1434ac5a0eb8b3954692aff89c1d8f919b360ef9e08fc",
    "10c31647a24072441ea4b6a23460761bcfea72c1699900b51c8f19135a74bd2a",
    "93899de081c793b577482eb97b82cb7fb09596c47d0350d5bc3ab51e7948c807",
    "93899de081c793b577482eb97b82cb7fb09596c47d0350d5bc3ab51e7948c807",
];

const RANGE_SHA256: [&str; 4] = [
    "c8053b4c51e7c49fdc50fa5837b47cb7e8016075635e18dfff6d5252ce553e2d",
    "08a6a70c1c374905657e6c7d909059bd475ca8b0f6131043a5a8c5b77b115ed1",
    "e369ce2b832156d673f13120f48febe945c91b191f2701f607b8fbc9aee00089",
    "ef94ab4e55f8da4d110ba203193090a6ac8de0673a3e82b3572243f913b82a45",
];

// check: REPROP-DATA-1, REPROP-ALIAS-1
#[test]
fn exact_aliases_and_distinct_identities() -> Result<(), &'static str> {
    if digest("abc") != "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad" {
        return Err("SHA-256 helper failed the standard vector");
    }
    let mut identities = HashSet::new();
    for ((family, expected), count) in FAMILIES
        .into_iter()
        .zip(ALIAS_SHA256)
        .zip([98, 80, 338, 338])
    {
        let mut accepted = BTreeMap::new();
        for (key, aliases) in rows(family) {
            let id = family.get(key).ok_or("specgraph assertion")?;
            if !identities.insert(id) {
                return Err("specgraph assertion");
            }
            for alias in aliases {
                if accepted.insert(alias, key).is_some()
                    || family.get(alias) != Some(id)
                    || !family
                        .pairs()
                        .iter()
                        .all(|name| pair(name, alias) == Some(id))
                    || matches!(family, Family::Category) && lone(alias) != Some(id)
                    || matches!(family, Family::Script | Family::Extensions)
                        && lone(alias).is_some()
                {
                    return Err("specgraph assertion");
                }
            }
        }
        if accepted.len() != count {
            return Err("specgraph assertion");
        }
        let stream: String = accepted
            .iter()
            .map(|(alias, key)| format!("{alias}\t{key}\n"))
            .collect();
        if digest(&stream) != expected {
            return Err("specgraph assertion");
        }
    }
    if identities.len() != 435 {
        return Err("specgraph assertion");
    }
    Ok(())
}

// check: REPROP-DATA-1, REPROP-QUERY-1
#[test]
fn complete_canonical_range_fingerprints() -> Result<(), &'static str> {
    for ((family, expected), count) in FAMILIES
        .into_iter()
        .zip(RANGE_SHA256)
        .zip([12428, 6564, 1708, 2067])
    {
        let mut stream = String::new();
        let mut total = 0;
        for (key, _) in rows(family) {
            let id = family.get(key).ok_or("specgraph assertion")?;
            let spans = ranges(id);
            total += spans.len();
            writeln!(stream, "{key}\t{}", spans.len()).expect("writing to a String cannot fail");
            for span in spans {
                writeln!(stream, "{:06X}\t{:06X}", span.first, span.last)
                    .expect("writing to a String cannot fail");
            }
        }
        if total != count || digest(&stream) != expected {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}

// check: REPROP-QUERY-1
#[test]
fn maximal_ranges_and_membership_edges() -> Result<(), &'static str> {
    for family in FAMILIES {
        for (key, _) in rows(family) {
            let id = family.get(key).ok_or("specgraph assertion")?;
            let spans = ranges(id);
            if spans
                .windows(2)
                .any(|pair| pair[0].last.saturating_add(1) >= pair[1].first)
                || contains(id, LAST + 1)
                || contains(id, u32::MAX)
            {
                return Err("specgraph assertion");
            }
            if spans.is_empty()
                && [0, 0x41, 0xd800, 0x1f600, LAST]
                    .into_iter()
                    .any(|p| contains(id, p))
            {
                return Err("specgraph assertion");
            }
            for span in spans {
                if span.first > span.last
                    || span.last > LAST
                    || !contains(id, span.first)
                    || !contains(id, span.last)
                    || !contains(id, span.first + (span.last - span.first) / 2)
                    || (span.first > 0 && contains(id, span.first - 1))
                    || contains(id, span.last + 1)
                {
                    return Err("specgraph assertion");
                }
            }
        }
    }
    Ok(())
}

// check: REPROP-ALIAS-1, REPROP-QUERY-1
#[test]
fn exact_spelling_and_utf16_rejections() -> Result<(), &'static str> {
    for value in [
        "",
        "ASCII ",
        "Ascii",
        "ASCI",
        "ascii",
        "WSpace",
        "Latin",
        "Latn",
        "sc",
        "IsGreek",
        "WhiteSpace",
        "White-space",
        "White Space",
        "gc=Lu",
        "Basic_Emoji",
        "Emoji_Keycap_Sequence",
        "RGI_Emoji_Modifier_Sequence",
        "RGI_Emoji_Flag_Sequence",
        "RGI_Emoji_Tag_Sequence",
        "RGI_Emoji_ZWJ_Sequence",
        "RGI_Emoji",
    ] {
        if lone(value).is_some() {
            return Err("specgraph assertion");
        }
    }
    for (name, value) in [
        ("", "Latin"),
        ("Script", ""),
        ("SC", "Latn"),
        ("sc", "latin"),
        ("scx", "grek"),
        ("ScriptExtensions", "Grek"),
        ("Script_Extensions ", "Grek"),
        ("GeneralCategory", "Lu"),
        ("gc", "Uppercase"),
        ("gc", "Zzzz"),
        ("sc", "L"),
        ("sc", "Old Persian"),
        ("sc", "Old-Persian"),
        ("sc1", "Latn"),
        ("ASCII", "Yes"),
        ("Bidi_Mirrored", "N"),
        ("Binary_Property", "Any"),
        ("Block", "Basic_Latin"),
    ] {
        if pair(name, value).is_some() {
            return Err("specgraph assertion");
        }
    }

    for invalid in [
        vec![0x0141, 0x53, 0x43, 0x49, 0x49],
        vec![0x41, 0x53, 0, 0x43, 0x49, 0x49],
        vec![0x41, 0x53, 0x43, 0x49, 0x49, 0xd800],
        vec![0xdc00, 0x41, 0x53, 0x43, 0x49, 0x49],
        vec![0xd801, 0xdc00],
        vec![0x41; 4096],
    ] {
        if resolve_lone(&invalid).is_some()
            || resolve_pair(&invalid, &[0x4c, 0x75]).is_some()
            || resolve_pair(&[0x67, 0x63], &invalid).is_some()
        {
            return Err("specgraph assertion");
        }
    }
    let widest = "Changes_When_NFKC_Casefolded";
    if widest.len() != 28 || lone(widest).is_none() || lone(&format!("{widest}_")).is_some() {
        return Err("specgraph assertion");
    }
    Ok(())
}

// check: REPROP-DATA-1, REPROP-QUERY-1
#[test]
fn source_defaults_and_independent_witnesses() -> Result<(), &'static str> {
    if !ranges(pair("sc", "Hrkt").ok_or("specgraph assertion")?).is_empty()
        || !ranges(pair("scx", "Katakana_Or_Hiragana").ok_or("specgraph assertion")?).is_empty()
    {
        return Err("specgraph assertion");
    }
    for (name, value, point, expected) in [
        ("", "ASCII", 0x7f, true),
        ("", "ASCII", 0x80, false),
        ("", "Any", LAST, true),
        ("", "Any", 0xd800, true),
        ("", "Any", 0xdfff, true),
        ("", "Any", 0x1f600, true),
        ("", "Assigned", 0xd800, true),
        ("", "Assigned", 0xdfff, true),
        ("", "Assigned", 0xe000, true),
        ("", "Assigned", 0xfdd0, false),
        ("", "Assigned", LAST, false),
        ("", "Cn", LAST, true),
        ("", "Cs", 0xd800, true),
        ("", "Cs", 0xdfff, true),
        ("", "Bidi_Mirrored", 0x28, true),
        ("", "Bidi_Mirrored", 0x2a, false),
        ("", "White_Space", 0x85, true),
        ("", "White_Space", 0xfeff, false),
        ("", "Extended_Pictographic", 0x1f02c, true),
        ("", "Uppercase", 0x2160, true),
        ("gc", "Lu", 0x2160, false),
        ("gc", "Nl", 0x2160, true),
        ("sc", "Common", 0x30fc, true),
        ("scx", "Common", 0x30fc, false),
        ("scx", "Hira", 0x30fc, true),
        ("scx", "Kana", 0x30fc, true),
        ("scx", "Latn", 0x41, true),
        ("sc", "Todr", 0x105c0, true),
        ("scx", "Todr", 0x105c0, true),
        ("sc", "Unknown", 0x0378, true),
        ("scx", "Zzzz", 0x0378, true),
        ("sc", "Zzzz", 0xd800, true),
    ] {
        let id = if name.is_empty() {
            lone(value)
        } else {
            pair(name, value)
        }
        .ok_or("specgraph assertion")?;
        if contains(id, point) != expected {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}

// Exact spellings transcribed independently from the pinned ECMA table and
// UCD PropertyValueAliases.txt. Each line starts with the registry stream key.
const BINARY: &str = "\
ASCII
ASCII_Hex_Digit AHex
Alphabetic Alpha
Any
Assigned
Bidi_Control Bidi_C
Bidi_Mirrored Bidi_M
Case_Ignorable CI
Cased
Changes_When_Casefolded CWCF
Changes_When_Casemapped CWCM
Changes_When_Lowercased CWL
Changes_When_NFKC_Casefolded CWKCF
Changes_When_Titlecased CWT
Changes_When_Uppercased CWU
Dash
Default_Ignorable_Code_Point DI
Deprecated Dep
Diacritic Dia
Emoji
Emoji_Component EComp
Emoji_Modifier EMod
Emoji_Modifier_Base EBase
Emoji_Presentation EPres
Extended_Pictographic ExtPict
Extender Ext
Grapheme_Base Gr_Base
Grapheme_Extend Gr_Ext
Hex_Digit Hex
IDS_Binary_Operator IDSB
IDS_Trinary_Operator IDST
ID_Continue IDC
ID_Start IDS
Ideographic Ideo
Join_Control Join_C
Logical_Order_Exception LOE
Lowercase Lower
Math
Noncharacter_Code_Point NChar
Pattern_Syntax Pat_Syn
Pattern_White_Space Pat_WS
Quotation_Mark QMark
Radical
Regional_Indicator RI
Sentence_Terminal STerm
Soft_Dotted SD
Terminal_Punctuation Term
Unified_Ideograph UIdeo
Uppercase Upper
Variation_Selector VS
White_Space space
XID_Continue XIDC
XID_Start XIDS
";

const CATEGORY: &str = "\
C Other
Cc Control cntrl
Cf Format
Cn Unassigned
Co Private_Use
Cs Surrogate
L Letter
LC Cased_Letter
Ll Lowercase_Letter
Lm Modifier_Letter
Lo Other_Letter
Lt Titlecase_Letter
Lu Uppercase_Letter
M Combining_Mark Mark
Mc Spacing_Mark
Me Enclosing_Mark
Mn Nonspacing_Mark
N Number
Nd Decimal_Number digit
Nl Letter_Number
No Other_Number
P Punctuation punct
Pc Connector_Punctuation
Pd Dash_Punctuation
Pe Close_Punctuation
Pf Final_Punctuation
Pi Initial_Punctuation
Po Other_Punctuation
Ps Open_Punctuation
S Symbol
Sc Currency_Symbol
Sk Modifier_Symbol
Sm Math_Symbol
So Other_Symbol
Z Separator
Zl Line_Separator
Zp Paragraph_Separator
Zs Space_Separator
";

const SCRIPT: &str = "\
Adlm Adlam
Aghb Caucasian_Albanian
Ahom
Arab Arabic
Armi Imperial_Aramaic
Armn Armenian
Avst Avestan
Bali Balinese
Bamu Bamum
Bass Bassa_Vah
Batk Batak
Beng Bengali
Bhks Bhaiksuki
Bopo Bopomofo
Brah Brahmi
Brai Braille
Bugi Buginese
Buhd Buhid
Cakm Chakma
Cans Canadian_Aboriginal
Cari Carian
Cham
Cher Cherokee
Chrs Chorasmian
Copt Coptic Qaac
Cpmn Cypro_Minoan
Cprt Cypriot
Cyrl Cyrillic
Deva Devanagari
Diak Dives_Akuru
Dogr Dogra
Dsrt Deseret
Dupl Duployan
Egyp Egyptian_Hieroglyphs
Elba Elbasan
Elym Elymaic
Ethi Ethiopic
Gara Garay
Geor Georgian
Glag Glagolitic
Gong Gunjala_Gondi
Gonm Masaram_Gondi
Goth Gothic
Gran Grantha
Grek Greek
Gujr Gujarati
Gukh Gurung_Khema
Guru Gurmukhi
Hang Hangul
Hani Han
Hano Hanunoo
Hatr Hatran
Hebr Hebrew
Hira Hiragana
Hluw Anatolian_Hieroglyphs
Hmng Pahawh_Hmong
Hmnp Nyiakeng_Puachue_Hmong
Hrkt Katakana_Or_Hiragana
Hung Old_Hungarian
Ital Old_Italic
Java Javanese
Kali Kayah_Li
Kana Katakana
Kawi
Khar Kharoshthi
Khmr Khmer
Khoj Khojki
Kits Khitan_Small_Script
Knda Kannada
Krai Kirat_Rai
Kthi Kaithi
Lana Tai_Tham
Laoo Lao
Latn Latin
Lepc Lepcha
Limb Limbu
Lina Linear_A
Linb Linear_B
Lisu
Lyci Lycian
Lydi Lydian
Mahj Mahajani
Maka Makasar
Mand Mandaic
Mani Manichaean
Marc Marchen
Medf Medefaidrin
Mend Mende_Kikakui
Merc Meroitic_Cursive
Mero Meroitic_Hieroglyphs
Mlym Malayalam
Modi
Mong Mongolian
Mroo Mro
Mtei Meetei_Mayek
Mult Multani
Mymr Myanmar
Nagm Nag_Mundari
Nand Nandinagari
Narb Old_North_Arabian
Nbat Nabataean
Newa
Nkoo Nko
Nshu Nushu
Ogam Ogham
Olck Ol_Chiki
Onao Ol_Onal
Orkh Old_Turkic
Orya Oriya
Osge Osage
Osma Osmanya
Ougr Old_Uyghur
Palm Palmyrene
Pauc Pau_Cin_Hau
Perm Old_Permic
Phag Phags_Pa
Phli Inscriptional_Pahlavi
Phlp Psalter_Pahlavi
Phnx Phoenician
Plrd Miao
Prti Inscriptional_Parthian
Rjng Rejang
Rohg Hanifi_Rohingya
Runr Runic
Samr Samaritan
Sarb Old_South_Arabian
Saur Saurashtra
Sgnw SignWriting
Shaw Shavian
Shrd Sharada
Sidd Siddham
Sind Khudawadi
Sinh Sinhala
Sogd Sogdian
Sogo Old_Sogdian
Sora Sora_Sompeng
Soyo Soyombo
Sund Sundanese
Sunu Sunuwar
Sylo Syloti_Nagri
Syrc Syriac
Tagb Tagbanwa
Takr Takri
Tale Tai_Le
Talu New_Tai_Lue
Taml Tamil
Tang Tangut
Tavt Tai_Viet
Telu Telugu
Tfng Tifinagh
Tglg Tagalog
Thaa Thaana
Thai
Tibt Tibetan
Tirh Tirhuta
Tnsa Tangsa
Todr Todhri
Toto
Tutg Tulu_Tigalari
Ugar Ugaritic
Vaii Vai
Vith Vithkuqi
Wara Warang_Citi
Wcho Wancho
Xpeo Old_Persian
Xsux Cuneiform
Yezi Yezidi
Yiii Yi
Zanb Zanabazar_Square
Zinh Inherited Qaai
Zyyy Common
Zzzz Unknown
";

mod sha256 {
    // Same FIPS 180-4 SHA-256 implementation used by PigIron artifact checks.

    const INITIAL: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    const ROUND: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    fn compress(state: &mut [u32; 8], block: &[u8]) {
        let mut words = [0_u32; 64];
        for (word, bytes) in words.iter_mut().zip(block.chunks_exact(4)) {
            *word = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        }
        for index in 16..64 {
            let x = words[index - 15];
            let y = words[index - 2];
            let sigma0 = x.rotate_right(7) ^ x.rotate_right(18) ^ (x >> 3);
            let sigma1 = y.rotate_right(17) ^ y.rotate_right(19) ^ (y >> 10);
            words[index] = words[index - 16]
                .wrapping_add(sigma0)
                .wrapping_add(words[index - 7])
                .wrapping_add(sigma1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
        for (constant, word) in ROUND.into_iter().zip(words) {
            let sum1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let choice = (e & f) ^ (!e & g);
            let t1 = h
                .wrapping_add(sum1)
                .wrapping_add(choice)
                .wrapping_add(constant)
                .wrapping_add(word);
            let sum0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let majority = (a & b) ^ (a & c) ^ (b & c);
            let t2 = sum0.wrapping_add(majority);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }

        for (value, word) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *value = value.wrapping_add(word);
        }
    }

    pub(crate) fn sha256(bytes: &[u8]) -> [u8; 32] {
        let mut state = INITIAL;
        let blocks = bytes.chunks_exact(64);
        let remainder = blocks.remainder();
        for block in blocks {
            compress(&mut state, block);
        }

        let mut tail = [0_u8; 64];
        tail[..remainder.len()].copy_from_slice(remainder);
        tail[remainder.len()] = 0x80;
        if remainder.len() >= 56 {
            compress(&mut state, &tail);
            tail = [0; 64];
        }
        tail[56..].copy_from_slice(&(bytes.len() as u64 * 8).to_be_bytes());
        compress(&mut state, &tail);

        let mut digest = [0_u8; 32];
        for (bytes, word) in digest.chunks_exact_mut(4).zip(state) {
            bytes.copy_from_slice(&word.to_be_bytes());
        }
        digest
    }
}
