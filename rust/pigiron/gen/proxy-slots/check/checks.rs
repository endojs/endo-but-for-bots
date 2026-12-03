#![forbid(unsafe_code)]

use core::{convert::Infallible, ptr};
use pigiron_proxy_slots::{ProxyKind, ProxyLinks, ProxySlots, RevokerSlot, revoke};

enum ObjectReference<'a> {
    Heap(&'a u64),
    Native(&'static str),
}

struct ProxyIdentity(&'static str);

struct ReadError(Box<u8>);

fn verdict(satisfied: bool) -> Result<(), &'static str> {
    if satisfied {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

// check: PROXY-SLOTS-LINKS-1
#[test]
fn live_links_keep_reference_roles_and_aliases() -> Result<(), &'static str> {
    let heap_9 = 9;
    let heap_10 = 10;
    let mixed = ProxySlots {
        kind: ProxyKind::Constructor,
        links: ProxyLinks::Live {
            target: ObjectReference::Native("Array"),
            handler: ObjectReference::Heap(&heap_9),
        },
    };
    let aliased = ProxySlots {
        kind: ProxyKind::NonCallable,
        links: ProxyLinks::Live {
            target: ObjectReference::Heap(&heap_10),
            handler: ObjectReference::Heap(&heap_10),
        },
    };

    verdict(
        matches!(
            mixed.links,
            ProxyLinks::Live {
                target: ObjectReference::Native("Array"),
                handler: ObjectReference::Heap(handler),
            } if ptr::eq(handler, &heap_9)
        ) && matches!(
            aliased.links,
            ProxyLinks::Live {
                target: ObjectReference::Heap(target),
                handler: ObjectReference::Heap(handler),
            } if ptr::eq(target, &heap_10) && ptr::eq(handler, target)
        ),
    )
}

// check: PROXY-SLOTS-KIND-1
#[test]
fn proxy_kinds_report_internal_method_presence() -> Result<(), &'static str> {
    let cases = [
        (ProxyKind::NonCallable, (false, false)),
        (ProxyKind::Callable, (true, false)),
        (ProxyKind::Constructor, (true, true)),
    ];
    verdict(
        cases
            .into_iter()
            .all(|(kind, expected)| (kind.is_callable(), kind.is_constructible()) == expected),
    )
}

// check: PROXY-SLOTS-LINKS-1, PROXY-SLOTS-KIND-1, PROXY-SLOTS-REVOKE-1, PROXY-SLOTS-INACTIVE-1
#[test]
fn live_revocation_clears_slots_and_preserves_kind() -> Result<(), &'static str> {
    let heap_9 = 9;
    let heap_10 = 10;
    let cases = [
        (
            "p1",
            ProxyKind::NonCallable,
            ObjectReference::Heap(&heap_9),
            ObjectReference::Native("Math"),
        ),
        (
            "p2",
            ProxyKind::Callable,
            ObjectReference::Native("Array.prototype.map"),
            ObjectReference::Heap(&heap_9),
        ),
        (
            "p1",
            ProxyKind::Constructor,
            ObjectReference::Native("Array"),
            ObjectReference::Heap(&heap_10),
        ),
    ];

    for (name, kind, target, handler) in cases {
        let slot = RevokerSlot::Active(ProxyIdentity(name));
        let RevokerSlot::Active(identity) = &slot else {
            return Err("specgraph assertion");
        };
        let record = ProxySlots {
            kind,
            links: ProxyLinks::Live { target, handler },
        };
        let mut read_counts = (0, 0);
        let result = revoke(&slot, |requested| {
            read_counts.0 += 1;
            read_counts.1 += u8::from(ptr::eq(requested, identity) && requested.0 == name);
            Ok::<_, Infallible>(record)
        });
        let Ok(Some(plan)) = result else {
            return Err("specgraph assertion");
        };

        verdict(
            read_counts == (1, 1)
                && ptr::eq(plan.proxy, identity)
                && plan.proxy_slots.kind == kind
                && matches!(plan.proxy_slots.links, ProxyLinks::Revoked)
                && matches!(plan.revoker_slot, RevokerSlot::Inactive),
        )?;
        let mut repeat_reads = 0;
        let repeat = revoke(&plan.revoker_slot, |_| {
            repeat_reads += 1;
            Err::<ProxySlots<ObjectReference<'_>>, _>(ReadError(Box::new(17)))
        });
        verdict(repeat_reads == 0 && matches!(repeat, Ok(None)))?;
    }
    Ok(())
}

// check: PROXY-SLOTS-REVOKE-1
#[test]
fn active_revoker_accepts_an_already_revoked_proxy_record() -> Result<(), &'static str> {
    let slot = RevokerSlot::Active(ProxyIdentity("p1"));
    let RevokerSlot::Active(identity) = &slot else {
        return Err("specgraph assertion");
    };
    let mut read = None;
    let result = revoke(&slot, |requested| {
        read = Some(ptr::eq(requested, identity));
        Ok::<_, Infallible>(ProxySlots::<ObjectReference<'_>> {
            kind: ProxyKind::Constructor,
            links: ProxyLinks::Revoked,
        })
    });
    let Ok(Some(plan)) = result else {
        return Err("specgraph assertion");
    };

    verdict(
        read == Some(true)
            && ptr::eq(plan.proxy, identity)
            && plan.proxy_slots.kind == ProxyKind::Constructor
            && matches!(plan.proxy_slots.links, ProxyLinks::Revoked)
            && matches!(plan.revoker_slot, RevokerSlot::Inactive),
    )
}

// check: PROXY-SLOTS-INACTIVE-1
#[test]
fn inactive_slot_never_attempts_a_lookup() -> Result<(), &'static str> {
    let slot = RevokerSlot::<ProxyIdentity>::Inactive;
    let mut calls = 0;
    let result = revoke(&slot, |_| {
        calls += 1;
        Ok::<_, Infallible>(ProxySlots::<ObjectReference<'_>> {
            kind: ProxyKind::Callable,
            links: ProxyLinks::Revoked,
        })
    });
    verdict(calls == 0 && matches!(result, Ok(None)))
}

// check: PROXY-SLOTS-ERROR-1, PROXY-SLOTS-REVOKE-1
#[test]
fn read_error_keeps_its_payload_and_allows_retry() -> Result<(), &'static str> {
    let slot = RevokerSlot::Active(ProxyIdentity("p2"));
    let RevokerSlot::Active(identity) = &slot else {
        return Err("specgraph assertion");
    };
    let failure = ReadError(Box::new(17));
    let payload_address = ptr::from_ref(failure.0.as_ref());
    let mut reads = Vec::new();
    let failed = revoke(&slot, |requested| {
        reads.push(ptr::eq(requested, identity));
        Err::<ProxySlots<ObjectReference<'_>>, _>(failure)
    });
    let Err(ReadError(payload)) = failed else {
        return Err("specgraph assertion");
    };
    verdict(reads == [true] && ptr::eq(payload_address, payload.as_ref()) && *payload == 17)?;

    let heap_9 = 9;
    let heap_10 = 10;
    let retry = revoke(&slot, |requested| {
        reads.push(ptr::eq(requested, identity));
        Ok::<_, ReadError>(ProxySlots {
            kind: ProxyKind::NonCallable,
            links: ProxyLinks::Live {
                target: ObjectReference::Heap(&heap_9),
                handler: ObjectReference::Heap(&heap_10),
            },
        })
    });
    let Ok(Some(plan)) = retry else {
        return Err("specgraph assertion");
    };
    verdict(
        reads == [true, true]
            && ptr::eq(plan.proxy, identity)
            && plan.proxy_slots.kind == ProxyKind::NonCallable
            && matches!(plan.proxy_slots.links, ProxyLinks::Revoked)
            && matches!(plan.revoker_slot, RevokerSlot::Inactive),
    )
}
