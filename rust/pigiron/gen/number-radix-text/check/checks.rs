#![forbid(unsafe_code)]

use pigiron_number_radix_text::number_radix_text;

const SIGN: u64 = 1 << 63;
const MIN_SUBNORMAL: u64 = 1;
const MAX_FINITE: u64 = 0x7fef_ffff_ffff_ffff;
const INFINITY: u64 = 0x7ff0_0000_0000_0000;
const CANONICAL_NAN: u64 = 0x7ff8_0000_0000_0000;
const MAX_OUTPUT_BYTES: usize = 1077;

// Exact-rational oracle fixtures. Decode the neighbors as fractions, use
// their midpoints as the allowed interval, and include endpoints only when
// the input has an even binary significand. For each digit count, intersect
// the interval with the integer coefficient ranges in every radix bucket
// touched by the interval. Compare the nearest coefficients by exact distance,
// coefficient parity, then magnitude. The maximum's virtual successor is 2^1024.
// "{N}" encodes N literal zero digits in the expected text.
#[rustfmt::skip]
const SUBNORMAL_AND_BINARY_POWER: &[(u64, u8, &str)] = &[
    (0x0000_0000_0000_0002, 2, "0.{1072}1"),
    (0x0000_0000_0000_0002, 3, "0.{676}1"),
    (0x0000_0000_0000_0002, 10, "1e-323"),
    (0x0000_0000_0000_0002, 16, "0.{268}8"),
    (0x0000_0000_0000_0002, 36, "0.{207}5"),
    (0x0000_0000_0000_0003, 2, "0.{1072}11"),
    (0x0000_0000_0000_0003, 3, "0.{676}12"),
    (0x0000_0000_0000_0003, 10, "1.5e-323"),
    (0x0000_0000_0000_0003, 16, "0.{268}c"),
    (0x0000_0000_0000_0003, 36, "0.{207}8"),
    (0x000f_ffff_ffff_fffe, 2, "0.{1022}111111111111111111111111111111111111111111111111111"),
    (0x000f_ffff_ffff_fffe, 3, "0.{644}102002100002110201011001212212201"),
    (0x000f_ffff_ffff_fffe, 10, "2.2250738585072004e-308"),
    (0x000f_ffff_ffff_fffe, 16, "0.{255}3ffffffffffff8"),
    (0x000f_ffff_ffff_fffe, 36, "0.{197}34lmua2oeur"),
    (0x000f_ffff_ffff_ffff, 2, "0.{1022}1111111111111111111111111111111111111111111111111111"),
    (0x000f_ffff_ffff_ffff, 3, "0.{644}1020021000021102010110012122122012"),
    (0x000f_ffff_ffff_ffff, 10, "2.225073858507201e-308"),
    (0x000f_ffff_ffff_ffff, 16, "0.{255}3ffffffffffffc"),
    (0x000f_ffff_ffff_ffff, 36, "0.{197}34lmua2oeut"),
    (0x0010_0000_0000_0000, 2, "0.{1021}1"),
    (0x0010_0000_0000_0000, 3, "0.{644}102002100002110201011001212212202"),
    (0x0010_0000_0000_0000, 10, "2.2250738585072014e-308"),
    (0x0010_0000_0000_0000, 16, "0.{255}4"),
    (0x0010_0000_0000_0000, 36, "0.{197}34lmua2oeuw"),
    (0x0010_0000_0000_0001, 2, "0.{1021}1{51}1"),
    (0x0010_0000_0000_0001, 3, "0.{644}1020021000021102010110012122122022"),
    (0x0010_0000_0000_0001, 10, "2.225073858507202e-308"),
    (0x0010_0000_0000_0001, 16, "0.{255}4{12}4"),
    (0x0010_0000_0000_0001, 36, "0.{197}34lmua2oeuy"),
    (0x3c9f_ffff_ffff_ffff, 2, "0.{53}11111111111111111111111111111111111111111111111111111"),
    (0x3c9f_ffff_ffff_ffff, 3, "0.{33}1211222202211210111202000001021112"),
    (0x3c9f_ffff_ffff_ffff, 10, "1.1102230246251564e-16"),
    (0x3c9f_ffff_ffff_ffff, 16, "0.{13}7ffffffffffffc"),
    (0x3c9f_ffff_ffff_ffff, 36, "0.{10}em2djky0vz3"),
    (0x3ca0_0000_0000_0000, 2, "0.{52}1"),
    (0x3ca0_0000_0000_0000, 3, "0.{33}121122220221121011120200000102112"),
    (0x3ca0_0000_0000_0000, 10, "1.1102230246251565e-16"),
    (0x3ca0_0000_0000_0000, 16, "0.{13}8"),
    (0x3ca0_0000_0000_0000, 36, "0.{10}em2djky0vz9"),
    (0x3ca0_0000_0000_0001, 2, "0.{52}1{51}1"),
    (0x3ca0_0000_0000_0001, 3, "0.{33}12112222022112101112020000010212"),
    (0x3ca0_0000_0000_0001, 10, "1.1102230246251568e-16"),
    (0x3ca0_0000_0000_0001, 16, "0.{13}8{12}8"),
    (0x3ca0_0000_0000_0001, 36, "0.{10}em2djky0vzl"),
    (0x3fef_ffff_ffff_ffff, 2, "0.11111111111111111111111111111111111111111111111111111"),
    (0x3fef_ffff_ffff_ffff, 3, "0.2222222222222222222222222222222221"),
    (0x3fef_ffff_ffff_ffff, 10, "0.9999999999999999"),
    (0x3fef_ffff_ffff_ffff, 16, "0.fffffffffffff8"),
    (0x3fef_ffff_ffff_ffff, 36, "0.zzzzzzzzzzl"),
    (0x3ff0_0000_0000_0000, 2, "1"),
    (0x3ff0_0000_0000_0000, 3, "1"),
    (0x3ff0_0000_0000_0000, 10, "1"),
    (0x3ff0_0000_0000_0000, 16, "1"),
    (0x3ff0_0000_0000_0000, 36, "1"),
    (0x3ff0_0000_0000_0001, 2, "1.{51}1"),
    (0x3ff0_0000_0000_0001, 3, "1.{32}1"),
    (0x3ff0_0000_0000_0001, 10, "1.{15}2"),
    (0x3ff0_0000_0000_0001, 16, "1.{12}1"),
    (0x3ff0_0000_0000_0001, 36, "1.{9}1"),
    (0x3fff_ffff_ffff_ffff, 2, "1.1111111111111111111111111111111111111111111111111111"),
    (0x3fff_ffff_ffff_ffff, 3, "1.222222222222222222222222222222222"),
    (0x3fff_ffff_ffff_ffff, 10, "1.9999999999999998"),
    (0x3fff_ffff_ffff_ffff, 16, "1.fffffffffffff"),
    (0x3fff_ffff_ffff_ffff, 36, "1.zzzzzzzzzz"),
    (0x4000_0000_0000_0000, 2, "10"),
    (0x4000_0000_0000_0000, 3, "2"),
    (0x4000_0000_0000_0000, 10, "2"),
    (0x4000_0000_0000_0000, 16, "2"),
    (0x4000_0000_0000_0000, 36, "2"),
    (0x4000_0000_0000_0001, 2, "10.{50}1"),
    (0x4000_0000_0000_0001, 3, "2.{31}1"),
    (0x4000_0000_0000_0001, 10, "2.{15}4"),
    (0x4000_0000_0000_0001, 16, "2.{12}2"),
    (0x4000_0000_0000_0001, 36, "2.{9}2"),
    (0x432f_ffff_ffff_ffff, 2, "1111111111111111111111111111111111111111111111111111.1"),
    (0x432f_ffff_ffff_ffff, 3, "210212120220220211102011121012020.1"),
    (0x432f_ffff_ffff_ffff, 10, "4503599627370495.5"),
    (0x432f_ffff_ffff_ffff, 16, "fffffffffffff.8"),
    (0x432f_ffff_ffff_ffff, 36, "18ce53un18f.i"),
    (0x4330_0000_0000_0000, 2, "1{52}"),
    (0x4330_0000_0000_0000, 3, "210212120220220211102011121012021"),
    (0x4330_0000_0000_0000, 10, "4503599627370496"),
    (0x4330_0000_0000_0000, 16, "1{13}"),
    (0x4330_0000_0000_0000, 36, "18ce53un18g"),
    (0x4330_0000_0000_0001, 2, "1{51}1"),
    (0x4330_0000_0000_0001, 3, "210212120220220211102011121012022"),
    (0x4330_0000_0000_0001, 10, "4503599627370497"),
    (0x4330_0000_0000_0001, 16, "1{12}1"),
    (0x4330_0000_0000_0001, 36, "18ce53un18h"),
    (0x7fef_ffff_ffff_fffd, 2, "11111111111111111111111111111111111111111111111111101{971}"),
    (0x7fef_ffff_ffff_fffd, 3, "1002020001202001210011200010011101{613}"),
    (0x7fef_ffff_ffff_fffd, 10, "1.7976931348623153e+308"),
    (0x7fef_ffff_ffff_fffd, 16, "ffffffffffffe8{242}"),
    (0x7fef_ffff_ffff_fffd, 36, "1a1e4vngaik{188}"),
    (0x7fef_ffff_ffff_fffe, 2, "1111111111111111111111111111111111111111111111111111{972}"),
    (0x7fef_ffff_ffff_fffe, 3, "1002020001202001210011200010011102{613}"),
    (0x7fef_ffff_ffff_fffe, 10, "1.7976931348623155e+308"),
    (0x7fef_ffff_ffff_fffe, 16, "fffffffffffff{243}"),
    (0x7fef_ffff_ffff_fffe, 36, "1a1e4vngaikc{187}"),
];

#[rustfmt::skip]
const DECIMAL_NOTATION: &[(u64, u8, &str)] = &[
    (0x3e7a_d7f2_9abc_af47, 10, "9.999999999999998e-8"),
    (0x3e7a_d7f2_9abc_af48, 10, "1e-7"),
    (0x3e7a_d7f2_9abc_af49, 10, "1.{15}1e-7"),
    (0x3eb0_c6f7_a0b5_ed8c, 10, "9.999999999999997e-7"),
    (0x3eb0_c6f7_a0b5_ed8d, 10, "0.000001"),
    (0x3eb0_c6f7_a0b5_ed8e, 10, "0.000001{15}2"),
    (0x4415_af1d_78b5_8c3f, 10, "99999999999999980000"),
    (0x4415_af1d_78b5_8c40, 10, "1{20}"),
    (0x4415_af1d_78b5_8c41, 10, "1{15}20000"),
    (0x444b_1ae4_d6e2_ef4f, 10, "999999999999999900000"),
    (0x444b_1ae4_d6e2_ef50, 10, "1e+21"),
    (0x444b_1ae4_d6e2_ef51, 10, "1.{15}1e+21"),
    (0x4480_f0cf_064d_d591, 10, "9.999999999999998e+21"),
    (0x4480_f0cf_064d_d592, 10, "1e+22"),
    (0x4480_f0cf_064d_d593, 10, "1.{15}2e+22"),
    (0x3e80_1b2b_29a4_692b, 10, "1.2e-7"),
    (0x4450_4356_1a88_2930, 10, "1.2e+21"),
];

#[rustfmt::skip]
const RADIX_POWER_NEIGHBORS: &[(u64, u8, &str)] = &[
    (0x3900_982a_e3f6_d1b2, 3, "0.{70}222222222222222222222222222222221"),
    (0x3900_982a_e3f6_d1b3, 3, "0.{69}1"),
    (0x3900_982a_e3f6_d1b4, 3, "0.{69}1{32}1"),
    (0x3fbc_71c7_1c71_c71b, 3, "0.00222222222222222222222222222222222"),
    (0x3fbc_71c7_1c71_c71c, 3, "0.01"),
    (0x3fbc_71c7_1c71_c71d, 3, "0.01{33}1"),
    (0x40ec_d51f_ffff_ffff, 3, "2222222222.22222222222222222222222"),
    (0x40ec_d520_0000_0000, 3, "1{10}"),
    (0x40ec_d520_0000_0001, 3, "1{10}.{22}1"),
    (0x44b5_2d02_c7e1_4af5, 10, "9.999999999999997e+22"),
    (0x44b5_2d02_c7e1_4af6, 10, "1e+23"),
    (0x44b5_2d02_c7e1_4af7, 10, "1.{15}1e+23"),
    (0x3aef_ffff_ffff_ffff, 16, "0.{20}fffffffffffff8"),
    (0x3af0_0000_0000_0000, 16, "0.{19}1"),
    (0x3af0_0000_0000_0001, 16, "0.{19}1{12}1"),
    (0x1fa0_1559_3836_6473, 36, "0.{100}zzzzzzzzzz"),
    (0x1fa0_1559_3836_6474, 36, "0.{99}1"),
    (0x1fa0_1559_3836_6475, 36, "0.{99}1{9}1"),
    (0x4232_3ede_3fff_ffff, 36, "zzzzzzz.zzz"),
    (0x4232_3ede_4000_0000, 36, "10000000"),
    (0x4232_3ede_4000_0001, 36, "10000000.001"),
    (0x4665_1716_8a45_23fc, 36, "zzzzzzzzzzd{9}"),
    (0x4665_1716_8a45_23fd, 36, "1{20}"),
    (0x4665_1716_8a45_23fe, 36, "1{10}m{9}"),
];

#[rustfmt::skip]
const CHOICE: &[(u64, u8, &str)] = &[
    (0x3fb9_9999_9999_999a, 2, "0.0001100110011001100110011001100110011001100110011001101"),
    (0x3fb9_9999_9999_999a, 3, "0.0022002200220022002200220022002201"),
    (0x3fb9_9999_9999_999a, 10, "0.1"),
    (0x3fb9_9999_9999_999a, 16, "0.1999999999999a"),
    (0x3fb9_9999_9999_999a, 36, "0.3lllllllllm"),
    (0x3ff1_9999_9999_999a, 2, "1.000110011001100110011001100110011001100110011001101"),
    (0x3ff1_9999_9999_999a, 3, "1.002200220022002200220022002200221"),
    (0x3ff1_9999_9999_999a, 10, "1.1"),
    (0x3ff1_9999_9999_999a, 16, "1.199999999999a"),
    (0x3ff1_9999_9999_999a, 36, "1.3llllllllm"),
    (0x3fd5_5555_5555_5555, 2, "0.010101010101010101010101010101010101010101010101010101"),
    (0x3fd5_5555_5555_5555, 3, "0.1"),
    (0x3fd5_5555_5555_5555, 10, "0.3333333333333333"),
    (0x3fd5_5555_5555_5555, 16, "0.55555555555554"),
    (0x3fd5_5555_5555_5555, 36, "0.c"),
    (0x3fe0_0000_0000_0000, 3, "0.1111111111111111111111111111111112"),
    (0x3fe0_0000_0000_0000, 5, "0.22222222222222222222223"),
    (0x3fe0_0000_0000_0000, 35, "0.hhhhhhhhhhi"),
    (0x3ff8_0000_0000_0000, 3, "1.111111111111111111111111111111111"),
    (0x3ff8_0000_0000_0000, 5, "1.22222222222222222222223"),
    (0x3ff8_0000_0000_0000, 35, "1.hhhhhhhhhhh"),
    (0x4004_0000_0000_0000, 3, "2.111111111111111111111111111111112"),
    (0x4004_0000_0000_0000, 5, "2.2222222222222222222222"),
    (0x4004_0000_0000_0000, 35, "2.hhhhhhhhhh"),
    (0x43b8_9772_11d4_78f9, 10, "1772010399298287900"),
    (0x43b8_9772_11d4_78fa, 10, "1772010399298288000"),
    (0x43b8_9772_11d4_78fb, 10, "1772010399298288400"),
    (0x43b5_7071_2963_e5f7, 36, "bqjauemz93w0"),
    (0x43b5_7071_2963_e5f8, 36, "bqjauemz9400"),
    (0x43b5_7071_2963_e5f9, 36, "bqjauemz94b0"),
    (0x43bf_fed2_5b21_73fd, 3, "120100201201110020100201221020020100000"),
    (0x43bf_fed2_5b21_73fe, 3, "120100201201110020100201221020021000000"),
    (0x43bf_fed2_5b21_73ff, 3, "120100201201110020100201221020021100000"),
    (0x43bf_fed2_5b21_73fd, 36, "hikzkbrexzp0"),
    (0x43bf_fed2_5b21_73fe, 36, "hikzkbrey000"),
    (0x43bf_fed2_5b21_73ff, 36, "hikzkbrey040"),
];

#[rustfmt::skip]
const EXTREMES: &[(u64, u8, &str)] = &[
    (0x0000_0000_0000_0001, 2, "0.{1073}1"),
    (0x0000_0000_0000_0001, 3, "0.{677}2"),
    (0x0000_0000_0000_0001, 4, "0.{536}1"),
    (0x0000_0000_0000_0001, 5, "0.{462}2"),
    (0x0000_0000_0000_0001, 6, "0.{415}3"),
    (0x0000_0000_0000_0001, 7, "0.{382}2"),
    (0x0000_0000_0000_0001, 8, "0.{357}1"),
    (0x0000_0000_0000_0001, 9, "0.{338}2"),
    (0x0000_0000_0000_0001, 10, "5e-324"),
    (0x0000_0000_0000_0001, 11, "0.{310}4"),
    (0x0000_0000_0000_0001, 12, "0.{299}3"),
    (0x0000_0000_0000_0001, 13, "0.{290}7"),
    (0x0000_0000_0000_0001, 14, "0.{282}b"),
    (0x0000_0000_0000_0001, 15, "0.{274}1"),
    (0x0000_0000_0000_0001, 16, "0.{268}4"),
    (0x0000_0000_0000_0001, 17, "0.{262}2"),
    (0x0000_0000_0000_0001, 18, "0.{257}4"),
    (0x0000_0000_0000_0001, 19, "0.{252}2"),
    (0x0000_0000_0000_0001, 20, "0.{248}4"),
    (0x0000_0000_0000_0001, 21, "0.{244}4"),
    (0x0000_0000_0000_0001, 22, "0.{240}2"),
    (0x0000_0000_0000_0001, 23, "0.{237}6"),
    (0x0000_0000_0000_0001, 24, "0.{234}b"),
    (0x0000_0000_0000_0001, 25, "0.{231}a"),
    (0x0000_0000_0000_0001, 26, "0.{228}5"),
    (0x0000_0000_0000_0001, 27, "0.{225}2"),
    (0x0000_0000_0000_0001, 28, "0.{223}7"),
    (0x0000_0000_0000_0001, 29, "0.{221}m"),
    (0x0000_0000_0000_0001, 30, "0.{218}2"),
    (0x0000_0000_0000_0001, 31, "0.{216}2"),
    (0x0000_0000_0000_0001, 32, "0.{214}2"),
    (0x0000_0000_0000_0001, 33, "0.{212}1"),
    (0x0000_0000_0000_0001, 34, "0.{211}n"),
    (0x0000_0000_0000_0001, 35, "0.{209}9"),
    (0x0000_0000_0000_0001, 36, "0.{207}3"),
    (0x7fef_ffff_ffff_ffff, 2, "11111111111111111111111111111111111111111111111111111{971}"),
    (0x7fef_ffff_ffff_ffff, 3, "10020200012020012100112000100111021{612}"),
    (0x7fef_ffff_ffff_ffff, 4, "333333333333333333333333332{485}"),
    (0x7fef_ffff_ffff_ffff, 5, "100230002332332434003303{418}"),
    (0x7fef_ffff_ffff_ffff, 6, "114012204513524143033{376}"),
    (0x7fef_ffff_ffff_ffff, 7, "4232622400360545131{346}"),
    (0x7fef_ffff_ffff_ffff, 8, "1777777777777777774{323}"),
    (0x7fef_ffff_ffff_ffff, 9, "106605205315010437{306}"),
    (0x7fef_ffff_ffff_ffff, 10, "1.7976931348623157e+308"),
    (0x7fef_ffff_ffff_ffff, 11, "10076964089841a07{280}"),
    (0x7fef_ffff_ffff_ffff, 12, "4a617b880b33281{271}"),
    (0x7fef_ffff_ffff_ffff, 13, "65304160030876a{262}"),
    (0x7fef_ffff_ffff_ffff, 14, "c529b39612722d{255}"),
    (0x7fef_ffff_ffff_ffff, 15, "14abd71665c0b7a{248}"),
    (0x7fef_ffff_ffff_ffff, 16, "fffffffffffff8{242}"),
    (0x7fef_ffff_ffff_ffff, 17, "46ad1b47adac0b{237}"),
    (0x7fef_ffff_ffff_ffff, 18, "52h011d73a63c{233}"),
    (0x7fef_ffff_ffff_ffff, 19, "13b2ec94ic5g1{229}"),
    (0x7fef_ffff_ffff_ffff, 20, "g5bed2f2ejg6f{224}"),
    (0x7fef_ffff_ffff_ffff, 21, "1acha263k6cjc{221}"),
    (0x7fef_ffff_ffff_ffff, 22, "6k3ij4f45bi9h{217}"),
    (0x7fef_ffff_ffff_ffff, 23, "34a4c4a8903l{215}"),
    (0x7fef_ffff_ffff_ffff, 24, "2madbj472f0k9{211}"),
    (0x7fef_ffff_ffff_ffff, 25, "52f0dhiej0i3{209}"),
    (0x7fef_ffff_ffff_ffff, 26, "g18aa975onj{207}"),
    (0x7fef_ffff_ffff_ffff, 27, "36i5659e09d7{204}"),
    (0x7fef_ffff_ffff_ffff, 28, "10ia4ikf3jr9{202}"),
    (0x7fef_ffff_ffff_ffff, 29, "e4kg2kgf2kef{199}"),
    (0x7fef_ffff_ffff_ffff, 30, "a9e17ir6ifl{198}"),
    (0x7fef_ffff_ffff_ffff, 31, "apcg9guhmkt{196}"),
    (0x7fef_ffff_ffff_ffff, 32, "fvvvvvvvvvu{194}"),
    (0x7fef_ffff_ffff_ffff, 33, "wnw5kdhg109{192}"),
    (0x7fef_ffff_ffff_ffff, 34, "2mx7ifckfa3d{190}"),
    (0x7fef_ffff_ffff_ffff, 35, "9n8uysujhvp{189}"),
    (0x7fef_ffff_ffff_ffff, 36, "1a1e4vngail{188}"),
];

// FNV-1a of 32 NUL-terminated outputs per radix in xorshift order.
const SEEDED_DIGESTS: [u64; 35] = [
    0xa849_dfb8_2de3_ae21,
    0x7af1_485e_17df_ae9a,
    0xb8c4_a9e4_2875_24d4,
    0xcf64_5848_531b_fa34,
    0xd868_a8b7_cf4e_ff7d,
    0x3c24_c61a_35e4_4dac,
    0x51da_22af_8699_b833,
    0x5089_1eca_a31e_b250,
    0xcbe0_fd4a_65d7_d547,
    0x7a94_bde1_e663_7263,
    0xe205_b411_a1ab_4068,
    0x6d90_7a08_edb6_c607,
    0x6dab_4d76_adfa_c0a0,
    0x907e_bcc0_c5b1_cd4b,
    0x401a_62da_5a23_b830,
    0x3b8b_f503_e3bc_9193,
    0x2a2c_a036_7aa7_60ac,
    0xd046_83e1_b8bd_63c3,
    0xb095_9811_1614_25d6,
    0x84cd_d543_9b3f_e346,
    0xfe25_7307_0758_655f,
    0x1483_965a_c446_aeca,
    0x2a72_caab_7ddd_f080,
    0xec69_92b5_40a8_0bb1,
    0xe101_abef_87d1_890e,
    0x6480_179d_a89e_590b,
    0x4737_bcea_8372_f8c5,
    0x949a_d374_fef1_77c3,
    0x79cf_ac50_6ac7_300e,
    0x4bb2_85b3_68d1_0c32,
    0x81a9_4646_49f8_0448,
    0x0a09_36df_21c5_021e,
    0xd6dd_cda4_d85e_47c1,
    0xafe6_4685_9d16_88b2,
    0xc9d0_5e32_aecd_52fd,
];

fn expand(mut fixture: &str) -> Result<String, &'static str> {
    let mut text = String::new();
    while let Some((prefix, tail)) = fixture.split_once('{') {
        let (count, next) = tail
            .split_once('}')
            .ok_or("unterminated fixture zero count")?;
        let count: usize = count.parse().map_err(|_| "invalid fixture zero count")?;
        if count > MAX_OUTPUT_BYTES {
            return Err("fixture zero count exceeds output bound");
        }
        text.push_str(prefix);
        text.push_str(&"0".repeat(count));
        fixture = next;
    }
    text.push_str(fixture);
    Ok(text)
}

fn expect_text(bits: u64, radix: u8, expected: &str) -> Result<(), &'static str> {
    let actual = number_radix_text(bits, radix);
    if actual.as_deref() == Some(expected) {
        Ok(())
    } else {
        eprintln!("bits={bits:#018x}, radix={radix}: expected {expected:?}, got {actual:?}");
        Err("specgraph assertion")
    }
}

fn expect_signed_vectors(vectors: &[(u64, u8, &str)]) -> Result<(), &'static str> {
    for &(bits, radix, fixture) in vectors {
        let expected = expand(fixture)?;
        expect_text(bits, radix, &expected)?;
        expect_text(bits | SIGN, radix, &format!("-{expected}"))?;
    }
    Ok(())
}

// check: RADIX-TEXT-ROUND-1
#[test]
fn spells_special_values_in_every_radix() -> Result<(), &'static str> {
    for radix in 2..=36 {
        for (bits, expected) in [
            (0, "0"),
            (SIGN, "0"),
            (INFINITY, "Infinity"),
            (SIGN | INFINITY, "-Infinity"),
            (CANONICAL_NAN, "NaN"),
        ] {
            expect_text(bits, radix, expected)?;
        }
    }
    Ok(())
}

// check: RADIX-TEXT-ROUND-1
#[test]
fn handles_subnormal_transitions_and_asymmetric_binary_intervals() -> Result<(), &'static str> {
    expect_signed_vectors(SUBNORMAL_AND_BINARY_POWER)
}

// check: RADIX-TEXT-ROUND-1
#[test]
fn switches_decimal_notation_at_the_two_thresholds() -> Result<(), &'static str> {
    expect_signed_vectors(DECIMAL_NOTATION)
}

// check: RADIX-TEXT-ROUND-1
#[test]
fn normalizes_across_radix_powers() -> Result<(), &'static str> {
    expect_signed_vectors(RADIX_POWER_NEIGHBORS)
}

// check: RADIX-TEXT-ROUND-1
#[test]
fn minimizes_digits_and_resolves_exact_ties_and_midpoints() -> Result<(), &'static str> {
    expect_signed_vectors(CHOICE)
}

// check: RADIX-TEXT-ROUND-1, RADIX-TEXT-BOUND-1
#[test]
fn spells_finite_extrema_within_the_bound_in_every_radix() -> Result<(), &'static str> {
    expect_signed_vectors(EXTREMES)?;
    for radix in 2..=36 {
        for bits in [
            MIN_SUBNORMAL,
            SIGN | MIN_SUBNORMAL,
            MAX_FINITE,
            SIGN | MAX_FINITE,
        ] {
            if !number_radix_text(bits, radix)
                .is_some_and(|text| text.len() <= MAX_OUTPUT_BYTES && text.is_ascii())
            {
                eprintln!("output exceeded the ASCII bound for bits={bits:#018x}, radix={radix}");
                return Err("specgraph assertion");
            }
        }
    }
    Ok(())
}

fn xorshift(state: u64) -> u64 {
    let state = state ^ (state << 13);
    let state = state ^ (state >> 7);
    state ^ (state << 17)
}

// check: RADIX-TEXT-ROUND-1
#[test]
fn matches_seeded_binary64_samples_in_every_radix() -> Result<(), &'static str> {
    for (radix, expected) in (2..=36).zip(SEEDED_DIGESTS) {
        let mut state = 0x36b5_61f2_0b3d_3779;
        let mut digest = 0xcbf2_9ce4_8422_2325u64;
        for _ in 0..32 {
            state = xorshift(state);
            let bits = if state & INFINITY == INFINITY {
                state ^ (1 << 52)
            } else {
                state
            };
            let Some(text) = number_radix_text(bits, radix) else {
                eprintln!("no output for bits={bits:#018x}, radix={radix}");
                return Err("specgraph assertion");
            };
            for byte in text.bytes().chain([0]) {
                digest = (digest ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
            }
        }
        if digest != expected {
            eprintln!("radix={radix}: expected digest {expected:#018x}, got {digest:#018x}");
            return Err("specgraph assertion");
        }
    }
    Ok(())
}

fn expect_rejection(bits: u64, radix: u8) -> Result<(), &'static str> {
    if number_radix_text(bits, radix).is_none() {
        Ok(())
    } else {
        eprintln!("accepted invalid input bits={bits:#018x}, radix={radix}");
        Err("specgraph assertion")
    }
}

// check: RADIX-TEXT-BOUND-1
#[test]
fn rejects_every_invalid_radix_even_for_special_values() -> Result<(), &'static str> {
    for radix in (0..2).chain(37..=u8::MAX) {
        for bits in [
            0,
            SIGN,
            INFINITY,
            SIGN | INFINITY,
            CANONICAL_NAN,
            MIN_SUBNORMAL,
            MAX_FINITE,
        ] {
            expect_rejection(bits, radix)?;
        }
    }
    Ok(())
}

// check: RADIX-TEXT-BOUND-1
#[test]
fn rejects_noncanonical_nan_encodings() -> Result<(), &'static str> {
    for radix in 2..=36 {
        let mut state = 0x94b1_093b_985a_a355;
        for payload in [1, (1 << 51) - 1, (1 << 51) + 1, (1 << 52) - 1] {
            expect_rejection(INFINITY | payload, radix)?;
            expect_rejection(SIGN | INFINITY | payload, radix)?;
        }
        expect_rejection(SIGN | CANONICAL_NAN, radix)?;
        for _ in 0..16 {
            state = xorshift(state);
            let payload = (state & ((1 << 52) - 1)) | 1;
            expect_rejection(INFINITY | payload, radix)?;
            expect_rejection(SIGN | INFINITY | payload, radix)?;
        }
    }
    Ok(())
}
