#![forbid(unsafe_code)]

use core::{convert::Infallible, marker::PhantomPinned, ptr};
use pigiron_proxy_slots::{ProxyKind, ProxyLinks, ProxySlots, Revocation, RevokerSlot, revoke};

fn verdict(ok: bool) -> Result<(), &'static str> {
    if ok {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

// check: PROXY-SLOTS-KIND-1, PROXY-SLOTS-REVOKE-1
#[test]
fn already_revoked_records_retain_every_kind() -> Result<(), &'static str> {
    let revoker = RevokerSlot::Active(42);
    for kind in [
        ProxyKind::NonCallable,
        ProxyKind::Callable,
        ProxyKind::Constructor,
    ] {
        let mut reads = 0;
        let result = revoke(&revoker, |identity| {
            reads += usize::from(*identity == 42);
            Ok::<_, Infallible>(ProxySlots::<()> {
                kind,
                links: ProxyLinks::Revoked,
            })
        });
        verdict(
            reads == 1
                && matches!(result, Ok(Some(plan))
            if plan.proxy_slots.kind == kind
                && matches!(plan.proxy_slots.links, ProxyLinks::Revoked)
                && matches!(plan.revoker_slot, RevokerSlot::Inactive)),
        )?;
    }
    Ok(())
}

// check: PROXY-SLOTS-ERROR-1, PROXY-SLOTS-REVOKE-1
#[test]
fn revocation_accepts_a_borrowing_pinned_identity_and_borrowed_error() -> Result<(), &'static str> {
    let identity = String::from("slot");
    let error = String::from("failed lookup");
    let revoker = RevokerSlot::Active((identity.as_str(), PhantomPinned));
    let RevokerSlot::Active(stored) = &revoker else {
        return Err("specgraph assertion");
    };
    let result = revoke(&revoker, |requested| {
        verdict(ptr::eq(requested, stored)).map_err(|_| "wrong identity")?;
        Err::<ProxySlots<()>, _>(error.as_str())
    });
    verdict(matches!(result, Err(found) if ptr::eq(found, error.as_str())))
}

// check: PROXY-SLOTS-LINKS-1, PROXY-SLOTS-REVOKE-1
#[test]
fn same_reference_in_two_live_roles_can_be_revoked() -> Result<(), &'static str> {
    let revoker = RevokerSlot::Active(42);
    let result = revoke(&revoker, |_| {
        Ok::<_, Infallible>(ProxySlots {
            kind: ProxyKind::NonCallable,
            links: ProxyLinks::Live {
                target: (),
                handler: (),
            },
        })
    });
    verdict(matches!(result, Ok(Some(plan))
        if matches!(plan.proxy_slots.links, ProxyLinks::Revoked)
            && matches!(plan.revoker_slot, RevokerSlot::Inactive)))
}

// check: PROXY-SLOTS-LINKS-1
#[test]
fn cloned_live_links_preserve_distinct_reference_roles_and_aliases() -> Result<(), &'static str> {
    let target = Box::new(42);
    let handler = Box::new(42);
    let distinct = ProxyLinks::Live {
        target: target.as_ref(),
        handler: handler.as_ref(),
    };
    let aliased = ProxyLinks::Live {
        target: target.as_ref(),
        handler: target.as_ref(),
    };
    let preserved = |links: &ProxyLinks<&i32>, expected_handler: &i32| match links.clone() {
        ProxyLinks::Live {
            target: cloned_target,
            handler: cloned_handler,
        } => ptr::eq(cloned_target, target.as_ref()) && ptr::eq(cloned_handler, expected_handler),
        ProxyLinks::Revoked => false,
    };
    verdict(preserved(&distinct, &handler) && preserved(&aliased, &target))
}

// check: PROXY-SLOTS-LINKS-1, PROXY-SLOTS-REVOKE-1
#[test]
fn slot_variants_are_exhaustive_and_the_plan_is_a_public_record() -> Result<(), &'static str> {
    let identity = 42;
    let plan = Revocation {
        proxy: &identity,
        proxy_slots: ProxySlots::<()> {
            kind: ProxyKind::Callable,
            links: ProxyLinks::Revoked,
        },
        revoker_slot: RevokerSlot::Inactive,
    };
    let links_revoked = match plan.proxy_slots.links {
        ProxyLinks::Live { .. } => false,
        ProxyLinks::Revoked => true,
    };
    let revoker_inactive = match plan.revoker_slot {
        RevokerSlot::Active(_) => false,
        RevokerSlot::Inactive => true,
    };
    verdict(links_revoked && revoker_inactive && ptr::eq(plan.proxy, &identity))
}
