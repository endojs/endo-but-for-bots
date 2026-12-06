// Supplementary P1/Q1 check. Place below the frozen checks in the same Rust module.
// Precompile these scripts in addition to scripts(), then run on a fresh backend.
pub const Q1_REPLAY_SCRIPTS: &[(&str, &str)] = &[
    (
        "q1_replay_a",
        r#"
        "use strict";
        {
            let privateValue = 73;
            const first = new Promise(resolve => { globalThis.q1First = resolve; });
            const second = new Promise(resolve => { globalThis.q1Second = resolve; });
            globalThis.q1Change = delta => {
                privateValue += delta;
                return privateValue;
            };
            (async () => {
                const firstReply = await first;
                emit(new Uint8Array([44, firstReply, privateValue]));
                privateValue += firstReply;
                const secondReply = await second;
                emit(new Uint8Array([45, secondReply, privateValue, globalThis.q1Suffix === 4095 ? 1 : 0]));
                privateValue += secondReply;
            })().catch(() => emit(new Uint8Array([244])));
            emit(new Uint8Array([41]));
        }
    "#,
    ),
    (
        "q1_replay_b",
        r#"
        "use strict";
        {
            emit(new Uint8Array([42, globalThis.q1Change(0)]));
            emit(new Uint8Array([43, globalThis.q1Change(7)]));
            globalThis.q1First(9);
            // The first await reaction is runnable before this suffix job.
            Promise.resolve().then(() => {
                for (let i = 0; i < 4096; i += 1) {
                    globalThis.q1Suffix = i;
                }
            }).catch(() => emit(new Uint8Array([245])));
        }
    "#,
    ),
    (
        "q1_replay_read",
        r#"
        "use strict";
        emit(new Uint8Array([46, globalThis.q1Change(0)]));
        globalThis.q1Second(11);
        globalThis.q1Second(99);
        Promise.resolve().then(() => {
            emit(new Uint8Array([47, globalThis.q1Change(0)]));
        }).catch(() => emit(new Uint8Array([246])));
    "#,
    ),
];

pub fn q1_unpublished_replay(h: &mut impl Harness) {
    let initial = seed(h);

    let a = staged(h, 2, "q1_replay_a", FUNDED);
    let b = staged(h, 3, "q1_replay_b", FUNDED);
    assert_eq!(h.state(), initial);
    h.abort();
    h.reopen();
    assert_eq!(h.state(), initial);

    assert_eq!(staged(h, 2, "q1_replay_a", FUNDED), a);
    assert_eq!(h.state(), initial);
    require_one_short(h, 3, "q1_replay_b", b.1);
    assert_eq!(h.state(), initial);

    // The only submitted input after refusal is B. Its first two outputs
    // observe the restored lexical field, and its reply wakes A's first await.
    assert_eq!(staged(h, 3, "q1_replay_b", b.1), b);
    assert_eq!(h.state(), initial);
    h.publish(b"q1 replay cursor");
    let expected: &[&[u8]] = &[&[41], &[42, 73], &[43, 80], &[44, 9, 80]];
    let committed = durable(h, 3, b"q1 replay cursor", expected);

    h.reopen();
    assert_eq!(h.state(), committed);
    staged(h, 4, "q1_replay_read", FUNDED);
    assert_eq!(h.state(), committed);
    h.publish(b"q1 reopened read");
    let mut expected_after_read = expected.to_vec();
    expected_after_read.extend([&[46, 89][..], &[45, 11, 89, 1][..], &[47, 100][..]]);
    let observed = durable(h, 4, b"q1 reopened read", &expected_after_read);
    assert_eq!(observed.pending[..expected.len()], committed.pending);
}
