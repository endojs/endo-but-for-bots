#![forbid(unsafe_code)]

//! Ordering and progress for an already certified finalization eligibility view.

use core::num::NonZeroU64;

/// Clearing-input position followed by vat-wide registration ordinal.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Order {
    pub clearing_input: NonZeroU64,
    pub ordinal: NonZeroU64,
}

// req: ELIGORDER-KEY-1
impl Order {
    /// Inclusive upper bound for a certified input position.
    pub fn end_of(clearing_input: NonZeroU64) -> Self {
        Self {
            clearing_input,
            ordinal: NonZeroU64::MAX,
        }
    }

    pub fn encode(self) -> [u8; 16] {
        let mut bytes = [0; 16];
        bytes[..8].copy_from_slice(&self.clearing_input.get().to_be_bytes());
        bytes[8..].copy_from_slice(&self.ordinal.get().to_be_bytes());
        bytes
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let (clearing_input, ordinal) = bytes.split_at_checked(8)?;
        Some(Self {
            clearing_input: NonZeroU64::new(read_word(clearing_input)?)?,
            ordinal: NonZeroU64::new(read_word(ordinal)?)?,
        })
    }
}

/// Bounded eligibility locator. The ordinal remains the cell's identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Cell {
    pub owner: NonZeroU64,
    pub order: Order,
}

// req: ELIGORDER-KEY-1
impl Cell {
    pub fn encode_owner_key(self) -> [u8; 24] {
        let mut bytes = [0; 24];
        bytes[..8].copy_from_slice(&self.owner.get().to_be_bytes());
        bytes[8..].copy_from_slice(&self.order.encode());
        bytes
    }

    pub fn decode_owner_key(bytes: &[u8]) -> Option<Self> {
        let (owner, order) = bytes.split_at_checked(8)?;
        Some(Self {
            owner: NonZeroU64::new(read_word(owner)?)?,
            order: Order::decode(order)?,
        })
    }
}

/// An exact owner scope with an exclusive cursor and inclusive ceiling.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OwnerRange {
    pub owner: NonZeroU64,
    pub after: Option<Order>,
    pub through: Order,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum QueryError<E> {
    Index(E),
    OutsideScope,
}

/// Logical continuation of one job. Authentication and transactional installation
/// belong to the consumer of this kernel.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Job {
    range: OwnerRange,
    remaining: u64,
}

impl Job {
    // req: ELIGORDER-ADMIT-1
    /// Select an owner using the first vat-wide cell at or below `through`.
    pub fn admit<E>(
        through: Order,
        limit: NonZeroU64,
        seek: impl FnOnce(Order) -> Result<Option<Cell>, E>,
    ) -> Result<Option<Self>, QueryError<E>> {
        let Some(first) = seek(through).map_err(QueryError::Index)? else {
            return Ok(None);
        };
        if first.order > through {
            return Err(QueryError::OutsideScope);
        }
        Ok(Some(Self {
            range: OwnerRange {
                owner: first.owner,
                after: None,
                through,
            },
            remaining: limit.get(),
        }))
    }

    pub fn owner(self) -> NonZeroU64 {
        self.range.owner
    }

    pub fn remaining(self) -> u64 {
        self.remaining
    }

    // req: ELIGORDER-NEXT-1
    /// Return the next cell and its prospective continuation. The caller installs
    /// the continuation atomically with consumption of the cell.
    pub fn next<E>(
        self,
        seek: impl FnOnce(OwnerRange) -> Result<Option<Cell>, E>,
    ) -> Result<Option<(Cell, Self)>, QueryError<E>> {
        if self.remaining == 0 {
            return Ok(None);
        }
        let Some(cell) = seek(self.range).map_err(QueryError::Index)? else {
            return Ok(None);
        };
        if cell.owner != self.range.owner
            || cell.order > self.range.through
            || self.range.after.is_some_and(|after| cell.order <= after)
        {
            return Err(QueryError::OutsideScope);
        }
        Ok(Some((
            cell,
            Self {
                range: OwnerRange {
                    after: Some(cell.order),
                    ..self.range
                },
                remaining: self.remaining - 1,
            },
        )))
    }

    // req: ELIGORDER-RESUME-1
    pub fn encode(self) -> [u8; 50] {
        let mut bytes = [0; 50];
        bytes[0] = 1;
        bytes[1..9].copy_from_slice(&self.range.owner.get().to_be_bytes());
        bytes[9..25].copy_from_slice(&self.range.through.encode());
        bytes[25..33].copy_from_slice(&self.remaining.to_be_bytes());
        if let Some(after) = self.range.after {
            bytes[33] = 1;
            bytes[34..].copy_from_slice(&after.encode());
        }
        bytes
    }

    // req: ELIGORDER-RESUME-1
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let bytes: &[u8; 50] = bytes.try_into().ok()?;
        if bytes[0] != 1 {
            return None;
        }
        let owner = NonZeroU64::new(read_word(&bytes[1..9])?)?;
        let through = Order::decode(&bytes[9..25])?;
        let remaining = read_word(&bytes[25..33])?;
        let after = match bytes[33] {
            0 if remaining > 0 && bytes[34..] == [0; 16] => None,
            1 => {
                let after = Order::decode(&bytes[34..])?;
                if after > through {
                    return None;
                }
                Some(after)
            }
            _ => return None,
        };
        Some(Self {
            range: OwnerRange {
                owner,
                after,
                through,
            },
            remaining,
        })
    }
}

fn read_word(bytes: &[u8]) -> Option<u64> {
    Some(u64::from_be_bytes(bytes.try_into().ok()?))
}
