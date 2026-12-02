use crate::store::StoreError;

use super::corrupt;

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ObjectId(u64);

impl ObjectId {
    pub fn to_bytes(self) -> [u8; 8] {
        self.0.to_be_bytes()
    }

    pub fn from_bytes(bytes: [u8; 8]) -> Self {
        Self(u64::from_be_bytes(bytes))
    }

    pub(crate) fn read(bytes: &[u8]) -> Result<Self, StoreError> {
        let id = Self::from_bytes(
            bytes
                .try_into()
                .map_err(|_| corrupt("invalid object identity"))?,
        );
        if id.0 == 0 {
            return Err(corrupt("zero object identity"));
        }
        Ok(id)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Native {
    Map,
    MapGet,
    MapHas,
    MapSet,
    MapDelete,
    Uint8Array,
    Uint8ArraySubarray,
    ByteOut { identity: ObjectId, tag: u32 },
    ObjectToString,
    ObjectValueOf,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    String(Vec<u16>),
    Object(ObjectId),
    Native(Native),
}

impl From<&str> for Value {
    fn from(text: &str) -> Self {
        Self::String(text.encode_utf16().collect())
    }
}

const NAN: u64 = 0x7ff8_0000_0000_0000;

pub fn encode_value(value: &Value) -> Vec<u8> {
    let mut record = Vec::new();
    match value {
        Value::Undefined => record.push(0),
        Value::Null => record.push(1),
        Value::Bool(false) => record.push(2),
        Value::Bool(true) => record.push(3),
        Value::Number(number) => {
            record.push(4);
            let bits = if number.is_nan() {
                NAN
            } else {
                number.to_bits()
            };
            record.extend(bits.to_be_bytes());
        }
        Value::String(string) => {
            record.push(5);
            record.extend(string.iter().flat_map(|unit| unit.to_be_bytes()));
        }
        Value::Object(id) => {
            record.push(6);
            record.extend(id.to_bytes());
        }
        Value::Native(native) => {
            record.push(7);
            match native {
                Native::Map => record.push(1),
                Native::MapGet => record.push(2),
                Native::MapHas => record.push(3),
                Native::MapSet => record.push(4),
                Native::MapDelete => record.push(5),
                Native::Uint8Array => record.push(6),
                Native::Uint8ArraySubarray => record.push(7),
                Native::ByteOut { identity, tag } => {
                    record.push(8);
                    record.extend(identity.to_bytes());
                    record.extend(tag.to_be_bytes());
                }
                Native::ObjectToString => record.push(9),
                Native::ObjectValueOf => record.push(10),
            }
        }
    }
    record
}

pub(super) fn encode_map_key(value: &Value) -> Vec<u8> {
    if matches!(value, Value::Number(number) if *number == 0.0) {
        encode_value(&Value::Number(0.0))
    } else {
        encode_value(value)
    }
}

pub fn decode_value(record: &[u8]) -> Result<Value, StoreError> {
    match record {
        [0] => Ok(Value::Undefined),
        [1] => Ok(Value::Null),
        [2] => Ok(Value::Bool(false)),
        [3] => Ok(Value::Bool(true)),
        [4, rest @ ..] if rest.len() == 8 => {
            let bits = u64::from_be_bytes(rest.try_into().expect("eight bytes"));
            let number = f64::from_bits(bits);
            if number.is_nan() && bits != NAN {
                return Err(corrupt("noncanonical Number NaN"));
            }
            Ok(Value::Number(number))
        }
        [5, rest @ ..] if rest.len() % 2 == 0 => Ok(Value::String(
            rest.chunks_exact(2)
                .map(|unit| u16::from_be_bytes([unit[0], unit[1]]))
                .collect(),
        )),
        [6, rest @ ..] => Ok(Value::Object(ObjectId::read(rest)?)),
        [7, rest @ ..] => Ok(Value::Native(match rest {
            [1] => Native::Map,
            [2] => Native::MapGet,
            [3] => Native::MapHas,
            [4] => Native::MapSet,
            [5] => Native::MapDelete,
            [6] => Native::Uint8Array,
            [7] => Native::Uint8ArraySubarray,
            [8, authority @ .., a, b, c, d] if authority.len() == 8 => Native::ByteOut {
                identity: ObjectId::read(authority)?,
                tag: u32::from_be_bytes([*a, *b, *c, *d]),
            },
            [9] => Native::ObjectToString,
            [10] => Native::ObjectValueOf,
            _ => return Err(corrupt("invalid native selector")),
        })),
        _ => Err(corrupt("invalid value record")),
    }
}
