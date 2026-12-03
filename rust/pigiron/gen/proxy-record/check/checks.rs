#![forbid(unsafe_code)]

use core::num::NonZeroU64;

use pigiron_proxy_record::{
    MAX_INTRINSIC_NAME_BYTES, MAX_RECORD_BYTES, MAX_REFERENCE_BYTES, ObjectReference, PROXY_TAG,
    ProxyRecord, REVOKER_TAG, decode, encode,
};
use pigiron_proxy_slots::{ProxyKind, ProxyLinks, ProxySlots, RevokerSlot};

const ARRAY: &[u8] = b"\x07\x11Array";
const HEAP: &[u8] = b"\x06\x00\x00\x00\x00\x00\x00\x00\x09";
const BYTE_OUT: &[u8] = b"\x07\x08\x11\x22\x33\x44\x55\x66\x77\x88\xaa\xbb\xcc\xdd";
const BYTE_OUT_ZERO: &[u8] = b"\x07\x08\x11\x22\x33\x44\x55\x66\x77\x88\x00\x00\x00\x00";
const SENTINEL: u8 = 0xa5;

fn verdict(condition: bool) -> Result<(), &'static str> {
    condition.then_some(()).ok_or("specgraph assertion")
}

fn identity(value: u64) -> Result<NonZeroU64, &'static str> {
    NonZeroU64::new(value).ok_or("unexpected fixture identity")
}

fn live<'a>(
    kind: ProxyKind,
    target: ObjectReference<'a>,
    handler: ObjectReference<'a>,
) -> ProxyRecord<'a> {
    ProxyRecord::Proxy(ProxySlots {
        kind,
        links: ProxyLinks::Live { target, handler },
    })
}

fn live_bytes(kind: u8, target: &[u8], handler: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0x23, kind, 1];
    for reference in [target, handler] {
        bytes.push(reference.len().try_into().expect("fixture reference width"));
        bytes.extend_from_slice(reference);
    }
    bytes
}

fn exact(record: &ProxyRecord<'_>, bytes: &[u8]) -> Result<(), &'static str> {
    let decoded = decode(bytes).ok_or("specgraph assertion")?;
    verdict(&decoded == record)?;
    for value in [record, &decoded] {
        for capacity in 0..bytes.len() {
            let mut out = vec![SENTINEL; capacity];
            verdict(encode(value, &mut out).is_none())?;
            verdict(out.iter().all(|&byte| byte == SENTINEL))?;
        }
        for capacity in [bytes.len(), bytes.len() + 1] {
            let mut out = vec![SENTINEL; capacity];
            verdict(encode(value, &mut out) == Some(bytes.len()))?;
            verdict(&out[..bytes.len()] == bytes)?;
            verdict(out[bytes.len()..].iter().all(|&byte| byte == SENTINEL))?;
        }
    }
    Ok(())
}

fn reject(bytes: &[u8]) -> Result<(), &'static str> {
    verdict(decode(bytes).is_none())
}

// check: PROXY-RECORD-HEADER-1, PROXY-RECORD-LIVE-1, PROXY-RECORD-BOUNDS-1
#[test]
fn proxy_headers_preserve_all_kinds() -> Result<(), &'static str> {
    verdict(PROXY_TAG == 0x23 && REVOKER_TAG == 0x24)?;
    let heap = ObjectReference::Heap(identity(9)?);
    for (byte, kind) in [
        (0, ProxyKind::NonCallable),
        (1, ProxyKind::Callable),
        (2, ProxyKind::Constructor),
    ] {
        exact(
            &ProxyRecord::Proxy(ProxySlots {
                kind,
                links: ProxyLinks::Revoked,
            }),
            &[0x23, byte, 0],
        )?;
        exact(&live(kind, heap, heap), &live_bytes(byte, HEAP, HEAP))?;
        for trailing in [
            &[9][..],
            &[&[9], HEAP].concat(),
            &[&[7], ARRAY].concat(),
            &[&[7], ARRAY, &[9], HEAP].concat(),
        ] {
            reject(&[&[0x23, byte, 0], trailing].concat())?;
        }
    }
    for byte in u8::MIN..=u8::MAX {
        if byte != 0x23 && byte != 0x24 {
            reject(&[byte, 0, 0])?;
            reject(&[byte, 0])?;
        }
        if byte > 2 {
            reject(&[0x23, byte, 0])?;
            reject(&live_bytes(byte, ARRAY, HEAP))?;
        }
        if byte > 1 {
            reject(&[0x23, 0, byte])?;
            reject(&[0x24, byte])?;
        }
    }
    Ok(())
}

// check: PROXY-RECORD-LIVE-1, PROXY-RECORD-REFERENCE-1, PROXY-RECORD-BOUNDS-1
#[test]
fn live_roles_keep_reference_order_and_aliases() -> Result<(), &'static str> {
    let heap = ObjectReference::Heap(identity(9)?);
    let array = ObjectReference::Intrinsic("Array");
    let endowment = identity(0x1122_3344_5566_7788)?;
    let kind = ProxyKind::Constructor;
    exact(
        &live(kind, array, heap),
        b"\x23\x02\x01\x07\x07\x11Array\x09\x06\x00\x00\x00\x00\x00\x00\x00\x09",
    )?;
    exact(&live(kind, heap, array), &live_bytes(2, HEAP, ARRAY))?;
    let full_heap = ObjectReference::Heap(identity(0xfedc_ba98_7654_3210)?);
    let full_heap_bytes = b"\x06\xfe\xdc\xba\x98\x76\x54\x32\x10";
    exact(
        &live(kind, full_heap, heap),
        &live_bytes(2, full_heap_bytes, HEAP),
    )?;
    exact(
        &live(kind, heap, full_heap),
        &live_bytes(2, HEAP, full_heap_bytes),
    )?;
    for (tag, bytes) in [(0xaabb_ccdd, BYTE_OUT), (0, BYTE_OUT_ZERO)] {
        let byte_out = ObjectReference::ByteOut {
            identity: endowment,
            tag,
        };
        exact(&live(kind, byte_out, heap), &live_bytes(2, bytes, HEAP))?;
        exact(&live(kind, heap, byte_out), &live_bytes(2, HEAP, bytes))?;
        exact(
            &live(kind, byte_out, byte_out),
            &live_bytes(2, bytes, bytes),
        )?;
    }
    for (name, bytes) in [("é", &b"\x07\x11\xc3\xa9"[..]), ("x", &b"\x07\x11x"[..])] {
        let intrinsic = ObjectReference::Intrinsic(name);
        exact(
            &live(kind, intrinsic, intrinsic),
            &live_bytes(2, bytes, bytes),
        )?;
    }
    Ok(())
}

// check: PROXY-RECORD-LIVE-1, PROXY-RECORD-REFERENCE-1
#[test]
fn live_frames_reject_incomplete_and_surplus_bytes() -> Result<(), &'static str> {
    for (target, handler) in [(ARRAY, HEAP), (HEAP, BYTE_OUT), (BYTE_OUT, ARRAY)] {
        let bytes = live_bytes(2, target, handler);
        for length in 0..bytes.len() {
            reject(&bytes[..length])?;
        }
        reject(&[bytes.as_slice(), &[0x24]].concat())?;
        for width_index in [3, 4 + target.len()] {
            for width in u8::MIN..=u8::MAX {
                if width != bytes[width_index] {
                    let mut malformed = bytes.clone();
                    malformed[width_index] = width;
                    reject(&malformed)?;
                }
            }
        }
    }

    let adjacent = b"\x23\x00\x01\x03\x07\x11\xc3\xa9\x09\x06\x00\x00\x00\x00\x00\x00\x00\x09";
    reject(adjacent)?;
    let adjacent = b"\x23\x00\x01\x09\x06\x00\x00\x00\x00\x00\x00\x00\x09\x03\x07\x11\xc3\xa9";
    reject(adjacent)?;
    Ok(())
}

// check: PROXY-RECORD-REFERENCE-1, PROXY-RECORD-LIVE-1
#[test]
fn both_roles_reject_malformed_reference_forms() -> Result<(), &'static str> {
    let zero_heap = b"\x06\x00\x00\x00\x00\x00\x00\x00\x00";
    let zero_endowment = b"\x07\x08\x00\x00\x00\x00\x00\x00\x00\x00\xaa\xbb\xcc\xdd";
    for reference in [
        &zero_heap[..],
        &zero_endowment[..],
        &HEAP[..8],
        &[HEAP, &[0]].concat(),
        &BYTE_OUT[..13],
        &[BYTE_OUT, &[0]].concat(),
        b"\x00\x00\x00",
        b"\x07\x01",
        b"\x07\x0f\x01",
        b"\x07\x11",
        b"\x07\x11\xff",
        b"\x07\x11\xc0\xaf",
        b"\x07\x11\xed\xa0\x80",
        b"\x07\x11\xf4\x90\x80\x80",
        b"\x07\x11\xf0\x9f",
        &[&b"\x07\x11"[..], &[b'x'; 129]].concat(),
    ] {
        reject(&live_bytes(0, reference, HEAP))?;
        reject(&live_bytes(0, HEAP, reference))?;
    }
    for byte in u8::MIN..=u8::MAX {
        if byte != 0x06 && byte != 0x07 {
            let mut reference = HEAP.to_vec();
            reference[0] = byte;
            reject(&live_bytes(0, &reference, HEAP))?;
            reject(&live_bytes(0, HEAP, &reference))?;
        }
        if byte != 0x08 && byte != 0x11 {
            let mut reference = *b"\x07\x11x";
            reference[1] = byte;
            reject(&live_bytes(0, &reference, HEAP))?;
            reject(&live_bytes(0, HEAP, &reference))?;
        }
    }
    Ok(())
}

// check: PROXY-RECORD-REVOKER-1, PROXY-RECORD-HEADER-1, PROXY-RECORD-BOUNDS-1
#[test]
fn revokers_require_exact_identity_frames() -> Result<(), &'static str> {
    let active = b"\x24\x01\xfe\xdc\xba\x98\x76\x54\x32\x10";
    exact(
        &ProxyRecord::Revoker(RevokerSlot::Active(identity(0xfedc_ba98_7654_3210)?)),
        active,
    )?;
    exact(&ProxyRecord::Revoker(RevokerSlot::Inactive), b"\x24\x00")?;
    reject(&[])?;
    reject(&[0x24])?;
    for length in 2..active.len() {
        reject(&active[..length])?;
    }
    reject(b"\x24\x01\x00\x00\x00\x00\x00\x00\x00\x00")?;
    reject(&[active.as_slice(), &[0]].concat())?;
    reject(b"\x24\x00\x00")?;
    reject(b"\x24\x00\xfe\xdc\xba\x98\x76\x54\x32\x10")?;
    Ok(())
}

// check: PROXY-RECORD-BOUNDS-1, PROXY-RECORD-REFERENCE-1
#[test]
fn maximum_record_borrows_each_name_in_place() -> Result<(), &'static str> {
    verdict(MAX_INTRINSIC_NAME_BYTES == 128)?;
    verdict(MAX_REFERENCE_BYTES == 130)?;
    verdict(MAX_RECORD_BYTES == 265)?;
    let target = "x".repeat(128);
    let handler = "y".repeat(128);
    let record = live(
        ProxyKind::Callable,
        ObjectReference::Intrinsic(&target),
        ObjectReference::Intrinsic(&handler),
    );
    let mut bytes = [b'x'; 265];
    bytes[..6].copy_from_slice(b"\x23\x01\x01\x82\x07\x11");
    bytes[134..137].copy_from_slice(b"\x82\x07\x11");
    bytes[137..].fill(b'y');
    exact(&record, &bytes)?;
    for length in 0..bytes.len() {
        reject(&bytes[..length])?;
    }
    let Some(ProxyRecord::Proxy(ProxySlots {
        links:
            ProxyLinks::Live {
                target: ObjectReference::Intrinsic(decoded_target),
                handler: ObjectReference::Intrinsic(decoded_handler),
            },
        ..
    })) = decode(&bytes)
    else {
        return Err("specgraph assertion");
    };
    verdict(core::ptr::eq(decoded_target.as_bytes(), &bytes[6..134]))?;
    verdict(core::ptr::eq(decoded_handler.as_bytes(), &bytes[137..265]))?;
    reject(&[bytes.as_slice(), &[0]].concat())?;
    Ok(())
}

// check: PROXY-RECORD-BOUNDS-1, PROXY-RECORD-REFERENCE-1
#[test]
fn invalid_names_leave_every_destination_untouched() -> Result<(), &'static str> {
    let oversized = "x".repeat(129);
    let oversized_utf8 = "é".repeat(65);
    let valid = ObjectReference::Intrinsic("x");
    for name in ["", oversized.as_str(), oversized_utf8.as_str()] {
        let invalid = ObjectReference::Intrinsic(name);
        for (target, handler) in [(invalid, valid), (valid, invalid), (invalid, invalid)] {
            let record = live(ProxyKind::NonCallable, target, handler);
            for capacity in 0..=266 {
                let mut out = vec![SENTINEL; capacity];
                verdict(encode(&record, &mut out).is_none())?;
                verdict(out.iter().all(|&byte| byte == SENTINEL))?;
            }
        }
    }
    Ok(())
}
