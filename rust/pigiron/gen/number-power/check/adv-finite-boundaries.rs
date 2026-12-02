#![forbid(unsafe_code)]

use pigiron_number_power::exponentiate;

// Each row gives the base, exponent, and result bits from the pinned fdlibm reference.
fn check_vectors(vectors: &[(u64, u64, u64)]) -> Result<(), &'static str> {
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

// check: NUMBER-POWER-FINITE-1
#[test]
fn finite_near_unity_large_exponents() -> Result<(), &'static str> {
    check_vectors(&[
        (
            0x3ff0_0000_5017_7703,
            0xc1e1_b08c_9768_a35a,
            0x0010_0000_0000_0344,
        ),
        (
            0x3fef_ffff_985e_7422,
            0x41e4_77f0_9944_f3ea,
            0x101e_dfa4_50cd_a6b9,
        ),
        (
            0x3fef_ffff_8428_08e7,
            0x41e5_2a9f_efb1_8dde,
            0x04d7_781f_a101_72ea,
        ),
    ])
}

// check: NUMBER-POWER-FINITE-1
#[test]
fn finite_overflow_and_max_normal_boundary() -> Result<(), &'static str> {
    check_vectors(&[
        (
            0x3ff8_b58f_2f36_f94b,
            0x4099_84ee_78a6_61bc,
            0x7ff0_0000_0000_0000,
        ),
        (
            0x3ff3_5cc5_0078_d9c3,
            0x40ad_1247_cef3_6299,
            0x7fef_ffff_ffff_fd57,
        ),
    ])
}

// check: NUMBER-POWER-FINITE-1
#[test]
fn finite_logarithm_reduction_boundaries() -> Result<(), &'static str> {
    check_vectors(&[
        (
            0x3ff3_988e_155d_a5d1,
            0x4081_9122_5a16_f4b8,
            0x4a35_58b8_7f05_4bbe,
        ),
        (
            0x3ffb_b67a_9bf9_ac0d,
            0xc08f_86dc_742f_4034,
            0x0df6_9e80_1eb7_4a27,
        ),
        (
            0x3ffb_b67a_d0ae_2fdb,
            0xc092_1498_d827_ca5e,
            0x069f_94c4_f860_9011,
        ),
        (
            0x3ff3_988e_912e_fcc4,
            0x4096_e5ae_19e8_4ae8,
            0x5ab8_65dc_66a9_9b94,
        ),
        (
            0x3ff3_988e_9614_71ec,
            0xc09b_b7f4_9512_5cea,
            0x1f81_a300_57f7_00a3,
        ),
        (
            0x3ff3_988e_7ce3_ad04,
            0x40a0_8f91_66f8_5662,
            0x66af_f4ea_ca43_923a,
        ),
        (
            0x3ff3_988f_d10f_871a,
            0x4074_9409_9d77_fd5f,
            0x45f3_b57f_bfec_6d23,
        ),
        (
            0x3ff3_988e_1bf2_11ba,
            0xc098_5aa1_d44d_a775,
            0x2371_687f_4f25_e81e,
        ),
    ])
}

// check: NUMBER-POWER-FINITE-1
#[test]
fn finite_exponential_reduction_boundaries() -> Result<(), &'static str> {
    check_vectors(&[
        (
            0x3ff3_62cd_f0c7_01ec,
            0x3ffc_e31b_3efc_f895,
            0x3ff6_a09e_667f_3bcd,
        ),
        (
            0x3ff1_1562_24ee_6119,
            0x4070_dbe7_120c_6922,
            0x4186_a09e_667f_3c06,
        ),
    ])
}

// check: NUMBER-POWER-FINITE-1
#[test]
fn finite_exponential_reconstruction() -> Result<(), &'static str> {
    check_vectors(&[
        (
            0x3ff0_691b_c456_8a4e,
            0xc033_a26d_ad00_b35a,
            0x3fe3_7530_a77e_2b37,
        ),
        (
            0x3fef_ffff_72c2_55c3,
            0x41d7_a6dd_d539_08fb,
            0x1a47_aede_332d_3cf5,
        ),
        (
            0x3ff9_f4cf_b66c_b860,
            0xc07e_aa29_2101_d195,
            0x2a87_1cc3_a6d4_ab77,
        ),
    ])
}

// check: NUMBER-POWER-FINITE-1
#[test]
fn finite_exponential_reconstruction_p5_regression() -> Result<(), &'static str> {
    check_vectors(&[
        (
            0x3fef_ffff_ecbd_d318,
            0x41a3_83c1_aa2a_c122,
            0x3f67_12c0_d74a_f775,
        ),
        (
            0x3ff5_ae45_9cae_8e99,
            0x4057_1b12_5f60_e628,
            0x4276_d4d8_acc5_d5f0,
        ),
        (
            0x3ff0_0000_a596_da82,
            0x41ae_de11_b8dd_f9a3,
            0x4e55_b3e0_5d01_cc2b,
        ),
        (
            0x3fef_ffff_4fb6_bf00,
            0xc12e_7cac_e188_2a94,
            0x3ff6_3630_e778_1420,
        ),
        (
            0x3ff0_0000_396c_f90b,
            0x415e_a8e4_ad26_52b7,
            0x4016_5312_dd54_9539,
        ),
        (
            0x3ff8_6627_41d1_26db,
            0xc075_0049_5da5_92de,
            0x3325_d4d6_3114_33e5,
        ),
        (
            0x3d10_cd24_7eb9_c143,
            0x3fe4_8bb5_2ea1_a51f,
            0x3e16_cc0c_1065_1441,
        ),
        (
            0x3ff0_0000_dcdd_3b0d,
            0x4140_a832_f31a_cab9,
            0x4018_1c50_02d6_d376,
        ),
    ])
}

// check: NUMBER-POWER-FINITE-1
#[test]
fn half_power_restores_an_equal_intermediate_trial() -> Result<(), &'static str> {
    check_vectors(&[
        // sqrt(25/16) is exactly 5/4.
        (0x3ff9_0000_0000_0000, 0x3fe0_0000_0000_0000, 0x3ff4_0000_0000_0000),
        (0x3ff9_7b84_ced4_bb09, 0x3fe0_0000_0000_0000, 0x3ff4_312b_e0a4_fb7e),
    ])
}
