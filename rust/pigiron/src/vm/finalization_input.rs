//! Local payload codecs for the separate native collection and cleanup inputs.

use core::{fmt, num::NonZeroU64};

/// An explicit collection request with an empty payload.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CollectionInput;

/// A separate cleanup delivery carrying its unsigned callback limit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CleanupDeliveryInput {
    pub callback_limit: u64,
}

/// A malformed collection or cleanup payload.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinalizationPayloadError {
    CollectionWidth,
    CleanupWidth,
    ZeroCleanupLimit,
}

impl fmt::Display for FinalizationPayloadError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::CollectionWidth => "collection payload must be empty",
            Self::CleanupWidth => "cleanup payload must contain exactly eight bytes",
            Self::ZeroCleanupLimit => "cleanup callback limit must be positive",
        })
    }
}

impl std::error::Error for FinalizationPayloadError {}

impl CollectionInput {
    // req: CLEANUP69-INPUT-1
    pub const fn encode_payload(self) -> [u8; 0] {
        []
    }

    pub fn decode_payload(payload: &[u8]) -> Result<Self, FinalizationPayloadError> {
        if payload.is_empty() {
            Ok(Self)
        } else {
            Err(FinalizationPayloadError::CollectionWidth)
        }
    }
}

impl CleanupDeliveryInput {
    /// A directly constructed zero is invalid at the delivery boundary.
    pub const fn limit(self) -> Option<NonZeroU64> {
        NonZeroU64::new(self.callback_limit)
    }

    // req: CLEANUP69-INPUT-1
    pub fn encode_payload(self) -> Result<[u8; 8], FinalizationPayloadError> {
        let limit = self
            .limit()
            .ok_or(FinalizationPayloadError::ZeroCleanupLimit)?;
        Ok(limit.get().to_be_bytes())
    }

    pub fn decode_payload(payload: &[u8]) -> Result<Self, FinalizationPayloadError> {
        let bytes = payload
            .try_into()
            .map_err(|_| FinalizationPayloadError::CleanupWidth)?;
        let input = Self {
            callback_limit: u64::from_be_bytes(bytes),
        };
        input
            .limit()
            .ok_or(FinalizationPayloadError::ZeroCleanupLimit)?;
        Ok(input)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collection_has_only_an_empty_payload() {
        assert!(CollectionInput.encode_payload().is_empty());
        assert_eq!(CollectionInput::decode_payload(&[]), Ok(CollectionInput));
        for invalid in [&[0][..], &[1; 8][..]] {
            assert_eq!(
                CollectionInput::decode_payload(invalid),
                Err(FinalizationPayloadError::CollectionWidth)
            );
        }
    }

    #[test]
    fn cleanup_preserves_every_unsigned_limit_bit_in_big_endian_order() {
        for (limit, payload) in [
            (1, [0, 0, 0, 0, 0, 0, 0, 1]),
            (256, [0, 0, 0, 0, 0, 0, 1, 0]),
            (
                0x80_12_34_56_78_9a_bc_de,
                [0x80, 0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc, 0xde],
            ),
            (u64::MAX, [0xff; 8]),
        ] {
            let input = CleanupDeliveryInput {
                callback_limit: limit,
            };
            assert_eq!(input.limit(), NonZeroU64::new(limit));
            assert_eq!(input.encode_payload(), Ok(payload));
            assert_eq!(CleanupDeliveryInput::decode_payload(&payload), Ok(input));
        }
    }

    #[test]
    fn cleanup_rejects_wrong_widths_and_zero_in_both_forms() {
        for width in [0, 1, 7, 9, 16] {
            assert_eq!(
                CleanupDeliveryInput::decode_payload(&[0xff; 16][..width]),
                Err(FinalizationPayloadError::CleanupWidth)
            );
        }
        assert_eq!(
            CleanupDeliveryInput::decode_payload(&[0; 8]),
            Err(FinalizationPayloadError::ZeroCleanupLimit)
        );
        let zero = CleanupDeliveryInput { callback_limit: 0 };
        assert_eq!(zero.limit(), None);
        assert_eq!(
            zero.encode_payload(),
            Err(FinalizationPayloadError::ZeroCleanupLimit)
        );
    }
}
