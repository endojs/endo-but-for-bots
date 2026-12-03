//! Array string dispatch and fixed Uint8Array string assembly.

use super::{PropertyKey, Stop, StoreGroup, Value, Vm, VmResult};
use crate::{heap::Uint8View, vm::MAX_STRING_UNITS};

impl<G: StoreGroup> Vm<'_, G> {
    // req: ARRSTR-ARRAY-1, ARRSTR-WORK-1, ARRSTR-TURN-1
    pub(super) fn array_to_string(&mut self, receiver: &Value) -> VmResult<Value> {
        let object = self.box_iteration_receiver(receiver)?;
        let join = self.iterator_get(&object, &PropertyKey::from("join"))?;
        let method = if self.is_callable(&join)? {
            join
        } else {
            self.realm_intrinsic("Object.prototype.toString")
        };
        self.call(&object, &method, &[])
    }

    // req: ARRSTR-TYPED-JOIN-1, ARRSTR-WORK-1, ARRSTR-TURN-1
    pub(super) fn typed_array_join(
        &mut self,
        receiver: &Value,
        separator: &Value,
    ) -> VmResult<Value> {
        let Value::Object(id) = receiver else {
            return Err(Stop::TYPE_ERROR);
        };
        let view = self
            .heap
            .uint8_view_if_branded(*id)?
            .ok_or(Stop::TYPE_ERROR)?;
        let separator = if matches!(separator, Value::Undefined) {
            vec![u16::from(b',')]
        } else {
            let primitive = self.primitive(separator, true)?;
            self.string(&primitive)?
        };
        let length = u64::from(view.length);
        let least_width = length + length.saturating_sub(1) * separator.len() as u64;
        if least_width > MAX_STRING_UNITS as u64 {
            return Err(Stop::Resource("string-code-units"));
        }

        // The separator is the last guest call. Read each page on demand and
        // keep it only while consuming its bytes in view order.
        let mut page = None;
        let mut output = Vec::new();
        let page_bytes = Uint8View::PAGE_BYTES as u32;
        for index in 0..view.length {
            self.charge(1)?;
            let address = view.offset + index;
            let in_page = (address % page_bytes) as usize;
            if index == 0 || in_page == 0 {
                page = self.heap.read_page(view.buffer, address / page_bytes)?;
            }
            let byte = page.as_ref().map_or(0, |page| page[in_page]);
            let digits = byte.to_string();
            let separator = if index == 0 {
                &[]
            } else {
                separator.as_slice()
            };
            let added = separator.len() + digits.len();
            if output.len() + added > MAX_STRING_UNITS {
                return Err(Stop::Resource("string-code-units"));
            }
            self.charge_units(added)?;
            output.extend_from_slice(separator);
            output.extend(digits.bytes().map(u16::from));
        }
        Ok(Value::String(output))
    }
}
