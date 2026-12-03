#![forbid(unsafe_code)]

use core::num::NonZeroU64;

use pigiron_proxy_record::{ObjectReference, ProxyRecord, decode, encode};
use pigiron_proxy_slots::{ProxyKind, ProxyLinks, ProxySlots};

fn verdict(condition: bool) -> Result<(), &'static str> {
    condition.then_some(()).ok_or("specgraph assertion")
}

// check: PROXY-RECORD-HEADER-1, PROXY-RECORD-LIVE-1, PROXY-RECORD-REVOKER-1
#[test]
fn reserved_headers_and_states_reject_complete_payloads() -> Result<(), &'static str> {
    let live = *b"\x23\x02\x01\x03\x07\x11x\x03\x07\x11y";
    let active = *b"\x24\x01\xfe\xdc\xba\x98\x76\x54\x32\x10";
    for byte in u8::MIN..=u8::MAX {
        if byte != live[0] {
            let mut malformed = live;
            malformed[0] = byte;
            verdict(decode(&malformed).is_none())?;
        }
        if byte != active[0] {
            let mut malformed = active;
            malformed[0] = byte;
            verdict(decode(&malformed).is_none())?;
        }
        if byte != 1 {
            let mut malformed_live = live;
            malformed_live[2] = byte;
            verdict(decode(&malformed_live).is_none())?;
            let mut malformed_active = active;
            malformed_active[1] = byte;
            verdict(decode(&malformed_active).is_none())?;
        }
    }
    Ok(())
}

// check: PROXY-RECORD-LIVE-1, PROXY-RECORD-REFERENCE-1, PROXY-RECORD-BOUNDS-1
#[test]
fn exact_intrinsic_bytes_and_high_endowment_identity_round_trip() -> Result<(), &'static str> {
    let name = " é\0 ";
    let identity = NonZeroU64::MAX;
    let record = ProxyRecord::Proxy(ProxySlots {
        kind: ProxyKind::Callable,
        links: ProxyLinks::Live {
            target: ObjectReference::Intrinsic(name),
            handler: ObjectReference::ByteOut {
                identity,
                tag: u32::MAX,
            },
        },
    });
    let bytes = *b"\x23\x01\x01\x07\x07\x11 \xc3\xa9\0 \x0e\x07\x08\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff";
    verdict(decode(&bytes).as_ref() == Some(&record))?;
    let mut out = [0; 26];
    verdict(encode(&record, &mut out) == Some(bytes.len()))?;
    verdict(out == bytes)?;
    for selector in u8::MIN..=u8::MAX {
        // The same twelve payload bytes are invalid UTF-8, including with selector 0x11.
        if selector != 0x08 {
            let mut malformed = bytes;
            malformed[13] = selector;
            verdict(decode(&malformed).is_none())?;
        }
    }
    Ok(())
}

// check: PROXY-RECORD-LIVE-1, PROXY-RECORD-BOUNDS-1
#[test]
fn overdeclared_payload_widths_are_rejected() -> Result<(), &'static str> {
    for bytes in [
        &b"\x23\x00\x01\x82\x07\x11x"[..],
        &b"\x23\x00\x01\x03\x07\x11x\x82\x07\x11y"[..],
    ] {
        verdict(decode(bytes).is_none())?;
    }
    Ok(())
}
