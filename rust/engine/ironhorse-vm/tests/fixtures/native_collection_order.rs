#[test]
fn indexed_owner_radix_matches_historical_slot_order() {
    // G2 orders every indexed edge list by radix, including empty and
    // singleton lists. Include both sides of the 256-bucket boundary.
    let lengths = [0, 1, 31, 32, 255, 256, 257, 4_095, 4_096, 4_097, 8_193];
    let extremes = [
        0,
        1,
        255,
        256,
        65_535,
        65_536,
        0x7fff_ffff,
        0x8000_0000,
        u32::MAX - 1,
        u32::MAX,
    ];
    for length in lengths {
        let descending = (0..length).rev().collect::<Vec<_>>();
        let repeated = (0..length).map(|i| (i % 7) << 18).collect();
        let common_high = (0..length).rev().map(|i| 0xcafe_0000 | i).collect();
        let common_low = (0..length).rev().map(|i| (i << 16) | 0xfeba).collect();
        let extreme_values = (0..length)
            .map(|i| extremes[i as usize % extremes.len()])
            .collect();
        for input in [
            descending,
            repeated,
            common_high,
            common_low,
            extreme_values,
        ] {
            let mut actual: Vec<_> = input.into_iter().map(SlotIndex).collect();
            let mut expected = actual.clone();
            expected.sort_unstable_by_key(|slot| slot.0);
            order_indexed_owner_edges(&mut actual);
            assert_eq!(actual, expected);
        }
    }
}
