#![forbid(unsafe_code)]

use pigiron_number_power::exponentiate;

const SIGN: u64 = 1 << 63;
const INF: u64 = 0x7ff0_0000_0000_0000;
const NAN: u64 = 0x7ff8_0000_0000_0000;
const ONE: u64 = 0x3ff0_0000_0000_0000;

// The first two tables were extracted from spec/nodes/number-power.md.
// The remaining expected bits were computed offline from the SHA-256-verified
// Netlib e_pow.c 1.5 and s_scalbn.c 1.3. The harness used memcpy-based word
// access, modulo-2^32 scale adjustment, and the ARM64 FSQRT instruction.
// It checked nearest-even rounding and gradual underflow before reading inputs.
// Apple Clang 21.0.0 (clang-2100.3.34.2) invocation:
// clang -O2 -ffp-contract=off -fno-fast-math -fsanitize=undefined
//   -fno-sanitize-recover=undefined patched_e_pow.c patched_s_scalbn.c main.c -o reference
// Each input line is `<base bits in hex> <exponent bits in hex>` to ./reference.
// SHA-256 of patched_e_pow.c, patched_s_scalbn.c, words.h, and main.c respectively:
// 0d5eddf3a6898229b47cae9ea9cfe54c57398b15299b3ec727ca1bbdea295cc9
// 67296e493ad4b813d31c598851a6fe7f69642aae2d37b8aebee86b48ad68fc70
// b7cb870ee26302b289634a9d973270aad3c94dd900efa52dc13f4f2b72371e56
// 98f9fd17d482e5cf5e3d143077fff771e56c87abc0ae21081b85c6da7ef780e7
// The seeded sample uses Python Random(0xdcc0b400b856fd2b). CORE-MATH inputs
// are the first 24 data rows of src/binary64/pow/pow.wc (SHA-256
// c897217c786e157bc775dc75395c12de46e91e6f942462d41b776c7ad7d2e195).
// Only the inputs come from CORE-MATH. The expected bits use the pinned Netlib profile.

type Vector = (u64, u64, u64);

#[rustfmt::skip]
const CLASSIFICATION_VECTORS: &[Vector] = &[
    (0xfff0_0000_0000_0001, 0x8000_0000_0000_0000, 0x3ff0_0000_0000_0000),
    (0x3ff0_0000_0000_0000, 0xfff8_0000_0000_0042, 0x7ff8_0000_0000_0000),
    (0x7ff8_0000_0000_0042, 0x4000_0000_0000_0000, 0x7ff8_0000_0000_0000),
    (0xfff0_0000_0000_0000, 0x4008_0000_0000_0000, 0xfff0_0000_0000_0000),
    (0xfff0_0000_0000_0000, 0xbff0_0000_0000_0000, 0x8000_0000_0000_0000),
    (0xfff0_0000_0000_0000, 0xbfe0_0000_0000_0000, 0x0000_0000_0000_0000),
    (0x8000_0000_0000_0000, 0x4008_0000_0000_0000, 0x8000_0000_0000_0000),
    (0x8000_0000_0000_0000, 0xbff0_0000_0000_0000, 0xfff0_0000_0000_0000),
    (0x8000_0000_0000_0000, 0x3fe0_0000_0000_0000, 0x0000_0000_0000_0000),
    (0x0000_0000_0000_0000, 0xfff0_0000_0000_0000, 0x7ff0_0000_0000_0000),
    (0xbff0_0000_0000_0000, 0x7ff0_0000_0000_0000, 0x7ff8_0000_0000_0000),
    (0x3ff0_0000_0000_0000, 0xfff0_0000_0000_0000, 0x7ff8_0000_0000_0000),
    (0x3ff0_0000_0000_0001, 0x7ff0_0000_0000_0000, 0x7ff0_0000_0000_0000),
    (0x3ff0_0000_0000_0001, 0xfff0_0000_0000_0000, 0x0000_0000_0000_0000),
    (0x3fef_ffff_ffff_ffff, 0x7ff0_0000_0000_0000, 0x0000_0000_0000_0000),
    (0x3fef_ffff_ffff_ffff, 0xfff0_0000_0000_0000, 0x7ff0_0000_0000_0000),
    (0xc000_0000_0000_0000, 0x3fe0_0000_0000_0000, 0x7ff8_0000_0000_0000),
    (0xbff0_0000_0000_0000, 0x4330_0000_0000_0001, 0xbff0_0000_0000_0000),
    (0xbff0_0000_0000_0000, 0x433f_ffff_ffff_ffff, 0xbff0_0000_0000_0000),
    (0xbff0_0000_0000_0000, 0x4340_0000_0000_0000, 0x3ff0_0000_0000_0000),
    (0xc000_0000_0000_0000, 0xc090_cc00_0000_0000, 0x8000_0000_0000_0000),
    (0xc000_0000_0000_0000, 0x408f_f800_0000_0000, 0xffe0_0000_0000_0000),
    (0x4000_0000_0000_0000, 0x4090_0000_0000_0000, 0x7ff0_0000_0000_0000),
];

#[rustfmt::skip]
const SPECIFIED_FINITE_VECTORS: &[Vector] = &[
    (0x4000_0000_0000_0000, 0x3fe0_0000_0000_0000, 0x3ff6_a09e_667f_3bcd),
    (0x4000_0000_0000_0000, 0xbfe0_0000_0000_0000, 0x3fe6_a09e_667f_3bcc),
    (0x4008_0000_0000_0000, 0x3ff8_0000_0000_0000, 0x4014_c8dc_2e42_3980),
    (0x4024_0000_0000_0000, 0x3fb9_9999_9999_999a, 0x3ff4_248e_f8fc_2604),
    (0x3ff0_0000_0000_0001, 0x4330_0000_0000_0000, 0x4005_bf0a_8b14_5768),
    (0x3fef_ffff_ffff_ffff, 0x4340_0000_0000_0000, 0x3fd7_8b56_362c_ef38),
    (0x4000_0000_0000_0000, 0xc090_c800_0000_0000, 0x0000_0000_0000_0001),
    (0x4000_0000_0000_0000, 0xc090_cc00_0000_0000, 0x0000_0000_0000_0000),
    (0x0000_0000_0000_0001, 0x3fe0_0000_0000_0000, 0x1e60_0000_0000_0000),
    (0x7fef_ffff_ffff_ffff, 0x3ff0_0000_0000_0001, 0x7ff0_0000_0000_0000),
];

#[rustfmt::skip]
const REDUCTION_INTERVALS: &[Vector] = &[
    (0x3ff3_988e_ffff_ffff, 0xc022_4000_0000_0000, 0x3fc4_20a6_a2d4_5efb),
    (0x3ff3_988e_ffff_ffff, 0x3fd3_3333_3333_3333, 0x3ff1_00d9_ac82_a4c6),
    (0x3ff3_988e_ffff_ffff, 0x402b_8000_0000_0000, 0x4030_3de0_8f59_13af),
    (0x3ff3_988f_0000_0000, 0xc022_4000_0000_0000, 0x3fc4_20a6_a2d4_5ef2),
    (0x3ff3_988f_0000_0000, 0x3fd3_3333_3333_3333, 0x3ff1_00d9_ac82_a4c6),
    (0x3ff3_988f_0000_0000, 0x402b_8000_0000_0000, 0x4030_3de0_8f59_13bb),
    (0x3ff3_988f_0000_0001, 0xc022_4000_0000_0000, 0x3fc4_20a6_a2d4_5ee8),
    (0x3ff3_988f_0000_0001, 0x3fd3_3333_3333_3333, 0x3ff1_00d9_ac82_a4c7),
    (0x3ff3_988f_0000_0001, 0x402b_8000_0000_0000, 0x4030_3de0_8f59_13c6),
    (0x3ffb_b679_ffff_ffff, 0xc022_4000_0000_0000, 0x3f7b_4215_67b6_5e4e),
    (0x3ffb_b679_ffff_ffff, 0x3fd3_3333_3333_3333, 0x3ff2_ddc9_bc81_c960),
    (0x3ffb_b679_ffff_ffff, 0x402b_8000_0000_0000, 0x409d_c973_e646_faa9),
    (0x3ffb_b67a_0000_0000, 0xc022_4000_0000_0000, 0x3f7b_4215_67b6_5e45),
    (0x3ffb_b67a_0000_0000, 0x3fd3_3333_3333_3333, 0x3ff2_ddc9_bc81_c960),
    (0x3ffb_b67a_0000_0000, 0x402b_8000_0000_0000, 0x409d_c973_e646_fab8),
    (0x3ffb_b67a_0000_0001, 0xc022_4000_0000_0000, 0x3f7b_4215_67b6_5e3c),
    (0x3ffb_b67a_0000_0001, 0x3fd3_3333_3333_3333, 0x3ff2_ddc9_bc81_c960),
    (0x3ffb_b67a_0000_0001, 0x402b_8000_0000_0000, 0x409d_c973_e646_fac7),
];

#[rustfmt::skip]
const RECONSTRUCTION_AND_SCALE: &[Vector] = &[
    (0x4000_0000_0000_0000, 0xc090_cbff_ffff_fffe, 0x0000_0000_0000_0001),
    (0x4000_0000_0000_0000, 0xc090_cbff_ffff_ffff, 0x0000_0000_0000_0001),
    (0x4000_0000_0000_0000, 0xc090_cc00_0000_0000, 0x0000_0000_0000_0000),
    (0x4000_0000_0000_0000, 0xc090_cc00_0000_0001, 0x0000_0000_0000_0000),
    (0x4000_0000_0000_0000, 0xc090_cc00_0000_0002, 0x0000_0000_0000_0000),
    (0x4000_0000_0000_0000, 0xc090_c7ff_ffff_fffe, 0x0000_0000_0000_0001),
    (0x4000_0000_0000_0000, 0xc090_c7ff_ffff_ffff, 0x0000_0000_0000_0001),
    (0x4000_0000_0000_0000, 0xc090_c800_0000_0000, 0x0000_0000_0000_0001),
    (0x4000_0000_0000_0000, 0xc090_c800_0000_0001, 0x0000_0000_0000_0001),
    (0x4000_0000_0000_0000, 0xc090_c800_0000_0002, 0x0000_0000_0000_0001),
    (0x4000_0000_0000_0000, 0xc08f_efff_ffff_fffe, 0x0010_0000_0000_02c6),
    (0x4000_0000_0000_0000, 0xc08f_efff_ffff_ffff, 0x0010_0000_0000_0163),
    (0x4000_0000_0000_0000, 0xc08f_f000_0000_0000, 0x0010_0000_0000_0000),
    (0x4000_0000_0000_0000, 0xc08f_f000_0000_0001, 0x000f_ffff_ffff_fe9d),
    (0x4000_0000_0000_0000, 0xc08f_f000_0000_0002, 0x000f_ffff_ffff_fd3a),
    (0x4000_0000_0000_0000, 0x408f_ffff_ffff_fffe, 0x7fef_ffff_ffff_fa74),
    (0x4000_0000_0000_0000, 0x408f_ffff_ffff_ffff, 0x7fef_ffff_ffff_fd3a),
    (0x4000_0000_0000_0000, 0x4090_0000_0000_0000, 0x7ff0_0000_0000_0000),
    (0x4000_0000_0000_0000, 0x4090_0000_0000_0001, 0x7ff0_0000_0000_0000),
    (0x4000_0000_0000_0000, 0x4090_0000_0000_0002, 0x7ff0_0000_0000_0000),
    (0x0000_0000_0000_0001, 0x3fc0_0000_0000_0000, 0x378a_e89f_995a_d3ae),
    (0x0000_0000_0000_0001, 0xbfe8_0000_0000_0000, 0x7246_a09e_667f_3bcc),
    (0x0000_0000_0000_0001, 0x3ff0_0000_0000_0000, 0x0000_0000_0000_0001),
    (0x0000_0000_0000_0001, 0xbff0_0000_0000_0000, 0x7ff0_0000_0000_0000),
    (0x0000_0000_0000_0001, 0x4000_0000_0000_0000, 0x0000_0000_0000_0000),
    (0x0000_0000_0000_0001, 0x3fe0_0000_0000_0000, 0x1e60_0000_0000_0000),
    (0x0000_0000_0000_0003, 0x3fc0_0000_0000_0000, 0x378e_dea5_b7da_8c34),
    (0x0000_0000_0000_0003, 0xbfe8_0000_0000_0000, 0x7233_da57_e4f1_f791),
    (0x0000_0000_0000_0003, 0x3ff0_0000_0000_0000, 0x0000_0000_0000_0003),
    (0x0000_0000_0000_0003, 0xbff0_0000_0000_0000, 0x7ff0_0000_0000_0000),
    (0x0000_0000_0000_0003, 0x4000_0000_0000_0000, 0x0000_0000_0000_0000),
    (0x0000_0000_0000_0003, 0x3fe0_0000_0000_0000, 0x1e6b_b67a_e858_4caa),
    (0x000f_ffff_ffff_ffff, 0x3fc0_0000_0000_0000, 0x37f3_06fe_0a31_b715),
    (0x000f_ffff_ffff_ffff, 0xbfe8_0000_0000_0000, 0x6fd6_a09e_667f_3bce),
    (0x000f_ffff_ffff_ffff, 0x3ff0_0000_0000_0000, 0x000f_ffff_ffff_ffff),
    (0x000f_ffff_ffff_ffff, 0xbff0_0000_0000_0000, 0x7fd0_0000_0000_0001),
    (0x000f_ffff_ffff_ffff, 0x4000_0000_0000_0000, 0x0000_0000_0000_0000),
    (0x000f_ffff_ffff_ffff, 0x3fe0_0000_0000_0000, 0x1fff_ffff_ffff_ffff),
    (0x0010_0000_0000_0000, 0x3fc0_0000_0000_0000, 0x37f3_06fe_0a31_b715),
    (0x0010_0000_0000_0000, 0xbfe8_0000_0000_0000, 0x6fd6_a09e_667f_3bcc),
    (0x0010_0000_0000_0000, 0x3ff0_0000_0000_0000, 0x0010_0000_0000_0000),
    (0x0010_0000_0000_0000, 0xbff0_0000_0000_0000, 0x7fd0_0000_0000_0000),
    (0x0010_0000_0000_0000, 0x4000_0000_0000_0000, 0x0000_0000_0000_0000),
    (0x0010_0000_0000_0000, 0x3fe0_0000_0000_0000, 0x2000_0000_0000_0000),
    (0x0010_0000_0000_0001, 0x3fc0_0000_0000_0000, 0x37f3_06fe_0a31_b715),
    (0x0010_0000_0000_0001, 0xbfe8_0000_0000_0000, 0x6fd6_a09e_667f_3bcc),
    (0x0010_0000_0000_0001, 0x3ff0_0000_0000_0000, 0x0010_0000_0000_0001),
    (0x0010_0000_0000_0001, 0xbff0_0000_0000_0000, 0x7fcf_ffff_ffff_fffe),
    (0x0010_0000_0000_0001, 0x4000_0000_0000_0000, 0x0000_0000_0000_0000),
    (0x0010_0000_0000_0001, 0x3fe0_0000_0000_0000, 0x2000_0000_0000_0000),
    (0x7fef_ffff_ffff_ffff, 0x3fc0_0000_0000_0000, 0x47f0_0000_0000_0000),
    (0x7fef_ffff_ffff_ffff, 0xbfe8_0000_0000_0000, 0x0ff0_0000_0000_0000),
    (0x7fef_ffff_ffff_ffff, 0x3ff0_0000_0000_0000, 0x7fef_ffff_ffff_ffff),
    (0x7fef_ffff_ffff_ffff, 0xbff0_0000_0000_0000, 0x0004_0000_0000_0000),
    (0x7fef_ffff_ffff_ffff, 0x4000_0000_0000_0000, 0x7ff0_0000_0000_0000),
    (0x7fef_ffff_ffff_ffff, 0x3fe0_0000_0000_0000, 0x5fef_ffff_ffff_ffff),
    (0x4000_0000_0000_0000, 0xbfdf_ffff_ffff_ffff, 0x3fe6_a09e_667f_3bcd),
    (0x4000_0000_0000_0000, 0xbfe0_0000_0000_0000, 0x3fe6_a09e_667f_3bcc),
    (0x4000_0000_0000_0000, 0xbfe0_0000_0000_0001, 0x3fe6_a09e_667f_3bcc),
    (0x4000_0000_0000_0000, 0x3fdf_ffff_ffff_ffff, 0x3ff6_a09e_667f_3bcc),
    (0x4000_0000_0000_0000, 0x3fe0_0000_0000_0000, 0x3ff6_a09e_667f_3bcd),
    (0x4000_0000_0000_0000, 0x3fe0_0000_0000_0001, 0x3ff6_a09e_667f_3bcd),
];

#[rustfmt::skip]
const LARGE_EXPONENT_REDUCTION: &[Vector] = &[
    (0x3fef_fffe_ffff_ffff, 0x41e0_0000_ffff_ffff, 0x0000_0000_0000_0000),
    (0x3fef_fffe_ffff_ffff, 0xc1e0_0000_ffff_ffff, 0x7ff0_0000_0000_0000),
    (0x3fef_fffe_ffff_ffff, 0x41e0_0001_0000_0000, 0x0000_0000_0000_0000),
    (0x3fef_fffe_ffff_ffff, 0xc1e0_0001_0000_0000, 0x7ff0_0000_0000_0000),
    (0x3fef_fffe_ffff_ffff, 0x43f0_0000_ffff_ffff, 0x0000_0000_0000_0000),
    (0x3fef_fffe_ffff_ffff, 0xc3f0_0000_ffff_ffff, 0x7ff0_0000_0000_0000),
    (0x3fef_fffe_ffff_ffff, 0x43f0_0001_0000_0000, 0x0000_0000_0000_0000),
    (0x3fef_fffe_ffff_ffff, 0xc3f0_0001_0000_0000, 0x7ff0_0000_0000_0000),
    (0x3fef_ffff_ffff_ffff, 0x41e0_0000_ffff_ffff, 0x3fef_ffff_7fff_f900),
    (0x3fef_ffff_ffff_ffff, 0xc1e0_0000_ffff_ffff, 0x3ff0_0000_4000_0480),
    (0x3fef_ffff_ffff_ffff, 0x41e0_0001_0000_0000, 0x3fef_ffff_7fff_f900),
    (0x3fef_ffff_ffff_ffff, 0xc1e0_0001_0000_0000, 0x3ff0_0000_4000_0480),
    (0x3fef_ffff_ffff_ffff, 0x43f0_0000_ffff_ffff, 0x0000_0000_0000_0000),
    (0x3fef_ffff_ffff_ffff, 0xc3f0_0000_ffff_ffff, 0x7ff0_0000_0000_0000),
    (0x3fef_ffff_ffff_ffff, 0x43f0_0001_0000_0000, 0x0000_0000_0000_0000),
    (0x3fef_ffff_ffff_ffff, 0xc3f0_0001_0000_0000, 0x7ff0_0000_0000_0000),
    (0x3ff0_0000_0000_0001, 0x41e0_0000_ffff_ffff, 0x3ff0_0000_8000_0a00),
    (0x3ff0_0000_0000_0001, 0xc1e0_0000_ffff_ffff, 0x3fef_fffe_ffff_f400),
    (0x3ff0_0000_0000_0001, 0x41e0_0001_0000_0000, 0x3ff0_0000_8000_0a00),
    (0x3ff0_0000_0000_0001, 0xc1e0_0001_0000_0000, 0x3fef_fffe_ffff_f400),
    (0x3ff0_0000_0000_0001, 0x43f0_0000_ffff_ffff, 0x7ff0_0000_0000_0000),
    (0x3ff0_0000_0000_0001, 0xc3f0_0000_ffff_ffff, 0x0000_0000_0000_0000),
    (0x3ff0_0000_0000_0001, 0x43f0_0001_0000_0000, 0x7ff0_0000_0000_0000),
    (0x3ff0_0000_0000_0001, 0xc3f0_0001_0000_0000, 0x0000_0000_0000_0000),
    (0x3ff0_0001_0000_0000, 0x41e0_0000_ffff_ffff, 0x7ff0_0000_0000_0000),
    (0x3ff0_0001_0000_0000, 0xc1e0_0000_ffff_ffff, 0x0000_0000_0000_0000),
    (0x3ff0_0001_0000_0000, 0x41e0_0001_0000_0000, 0x7ff0_0000_0000_0000),
    (0x3ff0_0001_0000_0000, 0xc1e0_0001_0000_0000, 0x0000_0000_0000_0000),
    (0x3ff0_0001_0000_0000, 0x43f0_0000_ffff_ffff, 0x7ff0_0000_0000_0000),
    (0x3ff0_0001_0000_0000, 0xc3f0_0000_ffff_ffff, 0x0000_0000_0000_0000),
    (0x3ff0_0001_0000_0000, 0x43f0_0001_0000_0000, 0x7ff0_0000_0000_0000),
    (0x3ff0_0001_0000_0000, 0xc3f0_0001_0000_0000, 0x0000_0000_0000_0000),
    (0x3ff0_0000_0000_0001, 0x4330_0000_0000_0000, 0x4005_bf0a_8b14_5768),
    (0x3fef_ffff_ffff_ffff, 0xc340_0000_0000_0000, 0x4005_bf0a_8b14_576a),
];

#[rustfmt::skip]
const DETERMINISTIC_SAMPLE: &[Vector] = &[
    (0x3fd8_6eda_0962_e928, 0x4036_cc7e_ebc9_435a, 0x3df4_11f4_1241_089a),
    (0x3fe2_e68f_e65b_79a8, 0x407d_81b1_b331_4e8e, 0x2984_b035_f5cb_e3c1),
    (0x3ff9_d46d_8a36_4601, 0x3ed4_5f38_772c_7f57, 0x3ff0_0002_7071_f672),
    (0x3fdb_1515_3d90_f46f, 0x3f12_4396_4e1e_593b, 0x3fef_ff82_58e6_4604),
    (0x3fe3_6718_e71b_a5e7, 0x405e_57d6_7881_d0b0, 0x3a74_fe1d_604b_e224),
    (0x3fe5_9e86_387d_5d5f, 0x3f6c_cb49_f905_0e2e, 0x3fef_f4b7_5280_ebfd),
    (0x3fea_dc58_1fa1_0166, 0xc01a_b215_338f_81ac, 0x4009_bc23_e2db_d6ee),
    (0x3fe0_0a9d_11f8_c52c, 0xc054_afe5_9a36_379d, 0x4515_b288_3320_137a),
    (0x3fe6_285d_c52b_2a81, 0x3ffb_2de7_634e_4215, 0x3fe1_23a8_3ee8_9abf),
    (0x3fe6_1856_cf5e_96c3, 0xbfcf_b0fd_021f_d36c, 0x3ff1_895f_8d7c_5d9f),
    (0x3fef_9218_e7ba_c029, 0x3f77_b0be_c11d_42f3, 0x3fef_ff5c_2d6d_0a9c),
    (0x3fdf_0c1f_1e4a_37d3, 0xc02a_fdc4_94e7_2286, 0x40d0_f5ca_541c_eae0),
    (0x3fd4_176c_05cc_6a34, 0xc04c_e859_acf5_dd26, 0x45f8_e38c_11c7_178d),
    (0x4008_20a1_60b4_61f8, 0x3f32_05a1_ad64_b3a8, 0x3ff0_013e_5cda_4d47),
    (0x3ff7_3ae6_cee7_3f00, 0x3eec_9424_ec86_fb0b, 0x3ff0_0005_53f3_4330),
    (0x3fd9_001a_fa38_5d7f, 0x405a_eaf5_a956_9dfb, 0x36cf_aa84_9715_7528),
    (0x3fe3_9403_44b1_577c, 0x3fe8_45e2_3f8f_45b6, 0x3fe6_0b57_7612_cda8),
    (0x3fed_4460_eb39_52a1, 0x3f48_9956_fac1_1fba, 0x3fef_ff73_7608_af56),
    (0x3fd7_f44f_6a9b_f98c, 0x3fa6_1aed_2054_4203, 0x3fee_abb1_bf01_89eb),
    (0x3fe2_5f39_d48e_df56, 0xbfe0_d862_9f36_8ca3, 0x3ff5_6d94_dbec_d7ca),
    (0x4009_bc1e_a2f7_24d9, 0xc04e_c561_6ab1_ff1e, 0x3973_2e53_deca_1402),
    (0x3ff4_57a4_d402_3e5d, 0x3eea_6394_0309_5300, 0x3ff0_0003_2b10_872f),
    (0x3ff5_a4bb_cca4_9d4f, 0xbff5_e4bf_3342_abb3, 0x3fe5_2a2c_51c0_8103),
    (0x3ff2_e7b5_434d_88dc, 0x3ef8_f74b_8644_1c91, 0x3ff0_0004_2a59_2588),
    (0x400d_390b_fb2f_20cc, 0x3ffd_695c_5c79_233b, 0x4025_a40c_f27e_f4a4),
    (0x3ffb_db10_17b8_8e43, 0x3ed3_d7ff_55d3_7e65, 0x3ff0_0002_c026_bc16),
    (0x3fd3_5678_fc74_2155, 0xc001_f62f_9efd_7bed, 0x402d_60e3_32bd_4c6c),
    (0x400a_c3bf_2297_b7d3, 0x3f29_2cc4_df12_1c6d, 0x3ff0_00f3_3ee7_3088),
    (0x4003_215a_30d1_23f9, 0x4010_dc4e_3c69_9183, 0x4043_b8e1_8ddc_2498),
    (0x3ff0_d978_ecbf_e609, 0x3f1e_8e4f_1b00_8c92, 0x3ff0_0006_52ab_a09e),
    (0x3ffb_7ad9_9d1b_3f2d, 0xbf18_6de7_c076_57c8, 0x3fef_ff96_4c82_7af1),
    (0x3ff5_e7b9_0dd2_1a8d, 0xbee7_6d80_e0d1_8d73, 0x3fef_fff8_a3fc_085c),
    (0x3fe1_a260_1cde_51c1, 0xbf68_3fde_29ce_2cd5, 0x3ff0_073b_3d3c_e192),
    (0x3ff2_d3c4_ef40_2319, 0x3edc_a53b_ac8e_a91c, 0x3ff0_0001_2a4e_a6fb),
    (0x3fd2_120d_12a5_d908, 0xbfd5_4967_5191_fafe, 0x3ff8_5dc7_1306_b7e9),
    (0x3fe6_88fa_0b69_430c, 0x3f4a_1f95_291e_0bf2, 0x3fef_fdb5_cf35_b782),
    (0x3ff3_d057_b6f4_ab55, 0x405a_89cf_87a8_0614, 0x41fa_c062_e2f6_3898),
    (0x3fdb_5fce_fef1_84c9, 0xc078_641c_6d13_7586, 0x5dd1_eaab_fde5_3449),
    (0x3fee_e9ee_cf54_9e79, 0x3ecc_c55b_10d5_8450, 0x3fef_ffff_c069_a40c),
    (0x3fe2_2250_9145_95af, 0xbf75_9e81_90ce_43ab, 0x3ff0_0c4c_02c9_a644),
];

#[rustfmt::skip]
const CORE_MATH_INPUTS: &[Vector] = &[
    (0x431c_4269_c893_fd34, 0x3fd4_0000_0000_0000, 0x40ed_79ca_618b_9632),
    (0x3fef_ffff_ffff_fffc, 0x3fdf_ffff_ffff_ffff, 0x3fef_ffff_ffff_fffe),
    (0x3fef_ffff_ffff_fffc, 0xbfdf_ffff_ffff_fffd, 0x3ff0_0000_0000_0001),
    (0x3fef_ffff_ffff_fff0, 0xbfcf_ffff_ffff_fff6, 0x3ff0_0000_0000_0002),
    (0x3fef_ffff_ffff_fff8, 0xbfcf_ffff_ffff_fffb, 0x3ff0_0000_0000_0001),
    (0x3fea_e37e_d167_0326, 0x3fef_967d_f66a_2020, 0x3fea_f2f1_054b_c4b4),
    (0x3fe6_19e4_bd9e_9323, 0x3fd4_d31e_c6d4_4040, 0x3fec_5e8c_40cb_428a),
    (0x3fe5_85e1_1923_93de, 0x3fc2_74ce_fe28_8080, 0x3fee_38a9_3eb5_3e1e),
    (0x3fe9_0ba8_4474_f3e3, 0x3fe7_bc68_394a_2020, 0x3fea_ae83_31ce_5c8c),
    (0x3fe5_b8dc_01bf_e28a, 0x3fc2_1de9_31a8_8080, 0x3fee_4ae7_b330_f3d0),
    (0x3fe7_26cd_8f8a_a920, 0x3fdf_921e_84d4_4040, 0x3feb_4718_5aa1_cf90),
    (0x3fe1_d06c_ac40_07f7, 0x3fb2_999b_b051_0100, 0x3fee_aaae_1482_004e),
    (0x3fe3_9d20_4b41_f5e0, 0x3fd3_f91e_2254_4040, 0x3feb_7774_a418_3d60),
    (0x3fe8_eaa7_7ef9_5ed8, 0x3fe0_fb6a_0dca_2020, 0x3fec_0564_d52f_bcca),
    (0x3fe5_ac6d_6dc2_a1b2, 0x3fde_467e_38d4_4040, 0x3fea_9d06_5f15_fab6),
    (0x3fe1_73c7_8d53_50f6, 0x3fc7_44e2_57a8_8080, 0x3fec_a91c_3b07_2086),
    (0x3fe8_2f6e_211c_deb8, 0x3fee_1b5f_eb4a_2020, 0x3fe8_96d6_98c3_5e54),
    (0x3fe2_dd65_7f0c_3bfb, 0x3fef_7d83_d76a_2020, 0x3fe3_0637_b6d7_f886),
    (0x3fef_2ff9_248c_5e3f, 0x3fc7_b784_23a8_8080, 0x3fef_d90c_d8ad_61e6),
    (0x3fe7_6ad5_c929_2b65, 0x3fe0_fa8c_76aa_2020, 0x3feb_1d38_d8ce_d6d0),
    (0x3fe4_7963_c4df_dc9b, 0x3fda_0029_5594_4040, 0x3fea_b0cb_ea4f_edfc),
    (0x3fe0_0929_fb66_49ca, 0x3fea_8717_4451_417e, 0x3fe2_0c04_25b8_fa06),
    (0x3fe0_22b4_2ddd_8b2b, 0x3fec_4e3e_8c46_f468, 0x3fe1_767b_f0f6_aed2),
    (0x3fe0_2a79_712f_9e10, 0x3fe5_c14d_6e6c_ced4, 0x3fe4_1db2_7848_839a),
];

// 211 triples. SHA-256 of the lowercase, space-separated, LF-terminated hexadecimal rows:
// 39919f2323d38cf4eded59687fa883362ec3410a579c50b70a4231bf6e0c19e8

fn verify(vectors: &[Vector]) -> Result<(), &'static str> {
    for &(base, exponent, expected) in vectors {
        let actual = exponentiate(base, exponent);
        if actual != expected {
            eprintln!(
                "{base:016x} ** {exponent:016x}: expected {expected:016x}, got {actual:016x}"
            );
            return Err("specgraph assertion");
        }
    }
    Ok(())
}

// Independently model classification using binary64 numeric comparisons and
// exact integer remainder by two rather than reconstructing the significand.
fn classify(base: u64, exponent: u64) -> Option<u64> {
    let x = f64::from_bits(base);
    let y = f64::from_bits(exponent);
    if y.is_nan() {
        return Some(NAN);
    }
    if y == 0.0 {
        return Some(ONE);
    }
    if x.is_nan() {
        return Some(NAN);
    }
    let odd = y.is_finite() && y.abs() % 2.0 == 1.0;
    let sign = if x.is_sign_negative() && odd { SIGN } else { 0 };
    if x.is_infinite() || x == 0.0 {
        let magnitude = if x.is_infinite() == y.is_sign_positive() {
            INF
        } else {
            0
        };
        return Some(sign | magnitude);
    }
    if y.is_infinite() {
        if x.abs() == 1.0 {
            return Some(NAN);
        }
        return Some(if (x.abs() > 1.0) == y.is_sign_positive() {
            INF
        } else {
            0
        });
    }
    if x.is_sign_negative() && y != y.trunc() {
        return Some(NAN);
    }
    if x.abs() == 1.0 {
        return Some(sign | ONE);
    }
    None
}

fn sample(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

// check: NUMBER-POWER-CLASSIFY-1, NUMBER-POWER-FINITE-1
#[test]
fn specified_classification_and_extremes() -> Result<(), &'static str> {
    verify(CLASSIFICATION_VECTORS)
}

// check: NUMBER-POWER-CLASSIFY-1, NUMBER-POWER-FINITE-1
#[test]
fn exceptional_cross_product_and_payloads() -> Result<(), &'static str> {
    let bases = [
        0,
        SIGN,
        INF,
        SIGN | INF,
        NAN,
        SIGN | (INF + 1),
        ONE,
        SIGN | ONE,
        1,
        SIGN | 1,
        ONE - 1,
        SIGN | (ONE - 1),
        ONE + 1,
        SIGN | (ONE + 1),
    ];
    let mut exponents = vec![0, INF, INF + 1, NAN | 0x42, 1];
    for k in [0, 20, 21, 31, 32, 51, 52, 53] {
        let midpoint = ((k + 1023) as u64) << 52;
        exponents.extend([midpoint - 1, midpoint, midpoint + 1]);
        if k < 53 {
            let odd = (1_u64 << k) as f64 + 1.0;
            exponents.extend([odd.to_bits() - 1, odd.to_bits(), odd.to_bits() + 1]);
        }
    }
    for base in bases {
        for &magnitude in &exponents {
            for exponent in [magnitude, SIGN | magnitude] {
                if let Some(expected) = classify(base, exponent) {
                    verify(&[(base, exponent, expected)])?;
                }
            }
        }
    }

    let mut state = 0x5259_a6e7_71dc_b241;
    for _ in 0..1024 {
        let encoding = sample(&mut state);
        let payload = encoding & (SIGN | 0x000f_ffff_ffff_ffff);
        let nan = INF | payload | 1;
        let exponent = sample(&mut state);
        for (x, y) in [
            (encoding, nan),
            (nan, exponent),
            (nan, 0),
            (nan, SIGN),
            (encoding | SIGN, exponent),
        ] {
            if let Some(expected) = classify(x, y) {
                verify(&[(x, y, expected)])?;
            }
        }
    }
    Ok(())
}

// check: NUMBER-POWER-FINITE-1
#[test]
fn specified_finite_results() -> Result<(), &'static str> {
    verify(SPECIFIED_FINITE_VECTORS)
}

// check: NUMBER-POWER-FINITE-1
#[test]
fn midrange_logarithm_table_boundaries() -> Result<(), &'static str> {
    verify(REDUCTION_INTERVALS)
}

// check: NUMBER-POWER-FINITE-1
#[test]
fn input_normalization_early_paths_and_final_scaling() -> Result<(), &'static str> {
    verify(RECONSTRUCTION_AND_SCALE)
}

// check: NUMBER-POWER-CLASSIFY-1, NUMBER-POWER-FINITE-1
#[test]
fn large_exponent_shortcuts_and_sign() -> Result<(), &'static str> {
    verify(LARGE_EXPONENT_REDUCTION)?;
    let near_one = ONE + 1;
    let exponent = 0x4330_0000_0000_0001;
    verify(&[
        (near_one | SIGN, exponent, 0xc005_bf0a_8b14_576a),
        (near_one | SIGN, exponent | SIGN, 0xbfd7_8b56_362c_ef37),
    ])
}

// check: NUMBER-POWER-FINITE-1
#[test]
fn hard_cases_and_deterministic_finite_sample() -> Result<(), &'static str> {
    verify(CORE_MATH_INPUTS)?;
    verify(DETERMINISTIC_SAMPLE)
}

// The shared bit corpus supplies behavioral target evidence and exercises
// bounded branch families repeatedly in both traversal orders. Published
// resource bounds and linkage require separate artifact inspection.
// check: NUMBER-POWER-BOUNDS-1, NUMBER-POWER-TARGETS-1
#[test]
fn shared_corpus_replays_after_mixed_calls() -> Result<(), &'static str> {
    let groups = [
        CLASSIFICATION_VECTORS,
        SPECIFIED_FINITE_VECTORS,
        REDUCTION_INTERVALS,
        RECONSTRUCTION_AND_SCALE,
        LARGE_EXPONENT_REDUCTION,
        DETERMINISTIC_SAMPLE,
        CORE_MATH_INPUTS,
    ];
    for _ in 0..4 {
        for vectors in groups {
            verify(vectors)?;
        }
        for vectors in groups.into_iter().rev() {
            for vector in vectors.iter().rev() {
                verify(std::slice::from_ref(vector))?;
            }
        }
    }
    Ok(())
}
