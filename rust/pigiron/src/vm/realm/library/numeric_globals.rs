use pigiron_numeric_prefix::{parse_float, parse_int, trim_start};

use super::{argument, StoreGroup, Value, Vm, VmResult};
use crate::vm::{math::to_uint32, Stop, MAX_STRING_UNITS};

pub(super) enum NumericParser {
    Float,
    Int,
}

impl<G: StoreGroup> Vm<'_, G> {
    // req: NUMGLOBAL66-PARSE-1, NUMGLOBAL66-WORK-1
    pub(super) fn parse_numeric_global(
        &mut self,
        parser: NumericParser,
        args: &[Value],
    ) -> VmResult<Value> {
        self.charge(1)?;
        let primitive = self.primitive(argument(args, 0), true)?;
        let converted;
        let units = match primitive.as_ref() {
            Value::String(units) => units.as_slice(),
            // The entry debit prepays binary64 formatting, as in JSON's
            // ToString. The UTF-16 copy has its own ordinary string work.
            Value::Number(number) => {
                let text = crate::number::decimal(*number, self.profile);
                self.charge_units(text.len())?;
                converted = text.encode_utf16().collect::<Vec<_>>();
                &converted
            }
            value => {
                converted = self.string(value)?;
                &converted
            }
        };
        if units.len() > MAX_STRING_UNITS {
            return Err(Stop::Resource("string-code-units"));
        }
        self.charge_units(units.len())?;
        let trimmed = trim_start(units);
        let bits = match parser {
            NumericParser::Int => {
                let radix = to_uint32(self.metered_number(argument(args, 1))?) as i32;
                self.charge(16)?;
                parse_int(trimmed, radix)
            }
            NumericParser::Float => {
                self.charge(64)?;
                parse_float(trimmed)
            }
        };
        Ok(Value::Number(f64::from_bits(bits)))
    }
}
