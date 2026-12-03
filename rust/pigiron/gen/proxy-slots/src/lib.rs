#![forbid(unsafe_code)]

// req: PROXY-SLOTS-KIND-1
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProxyKind {
    NonCallable,
    Callable,
    Constructor,
}

impl ProxyKind {
    // req: PROXY-SLOTS-KIND-1
    pub fn is_callable(self) -> bool {
        matches!(self, Self::Callable | Self::Constructor)
    }

    // req: PROXY-SLOTS-KIND-1
    pub fn is_constructible(self) -> bool {
        matches!(self, Self::Constructor)
    }
}

// req: PROXY-SLOTS-LINKS-1
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProxyLinks<R> {
    Live { target: R, handler: R },
    Revoked,
}

// req: PROXY-SLOTS-LINKS-1, PROXY-SLOTS-KIND-1
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProxySlots<R> {
    pub kind: ProxyKind,
    pub links: ProxyLinks<R>,
}

// req: PROXY-SLOTS-LINKS-1
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RevokerSlot<I> {
    Active(I),
    Inactive,
}

// req: PROXY-SLOTS-REVOKE-1
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Revocation<'a, R, I> {
    pub proxy: &'a I,
    pub proxy_slots: ProxySlots<R>,
    pub revoker_slot: RevokerSlot<I>,
}

pub fn revoke<'a, R, I, E>(
    revoker: &'a RevokerSlot<I>,
    read: impl FnOnce(&I) -> Result<ProxySlots<R>, E>,
) -> Result<Option<Revocation<'a, R, I>>, E> {
    // req: PROXY-SLOTS-INACTIVE-1
    let RevokerSlot::Active(proxy) = revoker else {
        return Ok(None);
    };

    // req: PROXY-SLOTS-REVOKE-1, PROXY-SLOTS-ERROR-1
    let ProxySlots { kind, .. } = read(proxy)?;
    // req: PROXY-SLOTS-REVOKE-1, PROXY-SLOTS-KIND-1
    Ok(Some(Revocation {
        proxy,
        proxy_slots: ProxySlots {
            kind,
            links: ProxyLinks::Revoked,
        },
        revoker_slot: RevokerSlot::Inactive,
    }))
}
