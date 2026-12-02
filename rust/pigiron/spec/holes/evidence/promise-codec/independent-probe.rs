#![forbid(unsafe_code)]
use pigiron_promise_codec::*;
use pigiron_promise_jobs::*;

#[derive(Clone)]
struct Shape {
    wire: Vec<u8>,
    tags: Vec<(usize, u8)>,
}

impl Shape {
    fn new() -> Self { Self { wire: Vec::new(), tags: Vec::new() } }
    fn word(&mut self, n: u64) {
        self.wire.extend((0..8).rev().map(|shift| (n >> (shift * 8)) as u8));
    }
    fn tag(&mut self, tag: u8) {
        self.tags.push((self.wire.len(), tag));
        self.wire.push(tag);
    }
}

fn action(variant: u8, values: &[u64], out: &mut Shape) -> ReactionAction {
    if variant == 2 {
        out.tag(1);
        out.word(values[0]);
        return ReactionAction::Resume(ContinuationId(values[0]));
    }
    out.tag(0);
    out.tag(variant);
    let handler = (variant == 1).then(|| {
        out.word(values[0]);
        CallableId(values[0])
    });
    out.word(values[1]);
    ReactionAction::Then { handler, result: CapabilityId(values[1]) }
}

fn visits<T>(
    mut sample: impl FnMut(&[u64; 8]) -> Vec<(T, Shape)>,
    dec: impl Fn(&[u8]) -> Result<T, DecodeError>,
    enc: impl Fn(T) -> RecordBytes,
    rng: &mut u64,
    cases: &mut [u64; 4],
) where T: Copy + Eq + std::fmt::Debug {
    let schemas = sample(&[0; 8]);
    for trial in 0..4096 {
        let mut words = std::array::from_fn(|_| next(rng));
        if trial < 3 {
            words = [[0; 8], [u64::MAX; 8], [u64::MAX, 0, 1, 1 << 63, 0x0102030405060708, 127, 256, 1 << 40]][trial];
        }
        for (typed, shape) in sample(&words) {
            let wire = shape.wire;
            assert_eq!(enc(typed).as_slice(), wire);
            assert_eq!(dec(&wire), Ok(typed));
            cases[0] += 1;
            if trial < 3 {
                for length in 0..wire.len() {
                    assert_eq!(dec(&wire[..length]), Err(DecodeError::Truncated));
                    cases[1] += 1;
                }
                let trailing = [wire.as_slice(), &[0xff; 128]].concat();
                assert_eq!(dec(&trailing), Err(DecodeError::TrailingBytes));
                cases[1] += 1;
                for (offset, _) in shape.tags {
                    for byte in 0..=255u8 {
                        let mut wire = trailing.clone();
                        wire[offset] = byte;
                        for length in offset + 1..=shape_len_bound(&wire) {
                            check_wire(&schemas, &dec, &enc, &wire[..length]);
                            cases[2] += 1;
                        }
                    }
                }
            }
        }
    }
    for _ in 0..200_000 {
        let (_, schema) = &schemas[next(rng) as usize % schemas.len()];
        let length = next(rng) as usize % 72;
        let mut input = vec![0; length];
        for byte in &mut input {
            *byte = next(rng) as u8;
        }
        for &(offset, tag) in &schema.tags {
            if offset < length && next(rng) % 5 != 0 {
                input[offset] = tag;
            }
        }
        check_wire(&schemas, &dec, &enc, &input);
        cases[3] += 1;
    }
}

fn shape_len_bound(wire: &[u8]) -> usize { wire.len().min(53) }

fn check_wire<T: std::fmt::Debug>(
    schemas: &[(T, Shape)],
    dec: &impl Fn(&[u8]) -> Result<T, DecodeError>,
    enc: &impl Fn(T) -> RecordBytes,
    input: &[u8],
) {
    let matching = schemas.iter().find(|(_, schema)| schema.tags.iter()
        .all(|&(offset, tag)| input.get(offset).is_none_or(|&v| tag == v)));
    let expected = match matching {
        None => Some(DecodeError::InvalidTag),
        Some((_, s)) if input.len() < s.wire.len() => Some(DecodeError::Truncated),
        Some((_, s)) if input.len() > s.wire.len() => Some(DecodeError::TrailingBytes),
        Some(_) => None,
    };
    match dec(input) {
        Ok(value) => {
            assert_eq!(expected, None, "bytes {input:02x?}");
            assert_eq!(enc(value).as_slice(), input);
        }
        Err(error) => assert_eq!(Some(error), expected, "bytes {input:02x?}"),
    }
}

fn next(rng: &mut u64) -> u64 {
    *rng ^= *rng << 13;
    *rng ^= *rng >> 7;
    *rng ^= *rng << 17;
    *rng
}

fn key(selector: u8, values: &[u64]) -> Vec<u8> {
    let mut expected = Shape::new();
    expected.wire.extend("promise/".bytes());
    expected.tag(selector);
    for &word in values { expected.word(word); }
    expected.wire
}

// check: PROMISE-CODEC-KEY-1, PROMISE-CODEC-STATE-1, PROMISE-CODEC-REACTION-1, PROMISE-CODEC-JOB-1, PROMISE-CODEC-QUEUE-1, PROMISE-CODEC-DECODE-1
#[test]
fn independent_wire_grammar() -> Result<(), &'static str> {
    let mut rng = 0xa2389816ed1a8743;
    let mut cases = [0; 4];
    for i in 0..4096 {
        let (a, b) = match i {
            0 => (0, u64::MAX),
            1 => (u64::MAX, 0),
            _ => (next(&mut rng), next(&mut rng)),
        };
        assert_eq!(promise_state_key(PromiseId(a)).as_slice(), key(1, &[a]));
        assert_eq!(resolver_gate_key(ResolverGateId(a)).as_slice(), key(2, &[a]));
        assert_eq!(reaction_key(PromiseId(a), b).as_slice(), key(3, &[a, b]));
        assert_eq!(job_key(a).as_slice(), key(4, &[a]));
        assert_eq!(job_queue_key().as_slice(), key(5, &[]));
    }
    visits(|w| (0..3).map(|tag| {
        let mut s = Shape::new();
        s.tag(tag);
        s.word(w[0]);
        (match tag {
            0 => PromiseState::Pending { count: w[0] },
            1 => PromiseState::Settled(Completion::Fulfill(ValueId(w[0]))),
            _ => PromiseState::Settled(Completion::Reject(ValueId(w[0]))),
        }, s)
    }).collect(), decode_promise_state, encode_promise_state, &mut rng, &mut cases);
    visits(|_| [ResolverGate::Open, ResolverGate::Used].into_iter().enumerate().map(|(tag, gate)| {
        let mut s = Shape::new();
        s.tag(tag as u8);
        (gate, s)
    }).collect(), decode_resolver_gate, encode_resolver_gate, &mut rng, &mut cases);
    visits(|w| (0..9).map(|variant| {
        let mut s = Shape::new();
        let mut branch = |index, variant| {
            s.word(w[index]);
            ReactionBranch { compartment: CompartmentId(w[index]), action: action(variant, &w[index + 1..], &mut s) }
        };
        (Reaction { on_fulfilled: branch(0, variant / 3), on_rejected: branch(3, variant % 3) }, s)
    }).collect(), decode_reaction, encode_reaction, &mut rng, &mut cases);
    visits(|w| (0..14).map(|variant| {
        let mut s = Shape::new();
        let v = variant % 7;
        s.tag(u8::from(v == 6));
        s.word(w[0]);
        let script = variant >= 7;
        s.tag(u8::from(script));
        let active_script = script.then(|| {
            s.word(w[1]);
            ScriptId(w[1])
        });
        let kind = if v == 6 {
            for &word in &w[2..5] { s.word(word); }
            JobKind::Thenable { promise: PromiseId(w[2]), receiver: ValueId(w[3]), method: CallableId(w[4]) }
        } else {
            let action = action(v / 2, &w[2..], &mut s);
            s.tag(v % 2);
            s.word(w[4]);
            let value = ValueId(w[4]);
            let completion = if v % 2 == 0 { Completion::Fulfill(value) } else { Completion::Reject(value) };
            JobKind::Reaction { action, completion }
        };
        (Job { compartment: CompartmentId(w[0]), active_script, kind }, s)
    }).collect(), decode_job, encode_job, &mut rng, &mut cases);
    visits(|w| {
        let mut s = Shape::new();
        s.word(w[0]);
        s.word(w[1]);
        vec![(JobQueue { head: w[0], count: w[1] }, s)]
    }, decode_job_queue, encode_job_queue, &mut rng, &mut cases);
    eprintln!("20,480 keys; checked valid, prefixes/trailing, tag combinations, raw differential: {cases:?}");
    Ok(())
}

// check: PROMISE-CODEC-DECODE-1, PROMISE-CODEC-WORK-1
#[test]
fn long_trailing_slices() -> Result<(), &'static str> {
    use std::hint::black_box;
    use std::time::Instant;
    let mut storage = vec![0; 8 * 1024 * 1024];
    storage[0] = 1;
    for length in [1024 * 1024, 8 * 1024 * 1024, 1024 * 1024, 8 * 1024 * 1024] {
        let input = &storage[..length];
        let now = Instant::now();
        for _ in 0..1_000_000 {
            assert_eq!(decode_job(black_box(input)), Err(DecodeError::TrailingBytes));
        }
        eprintln!("{length} bytes, 1M calls: {:?}", now.elapsed());
    }
    Ok(())
}
