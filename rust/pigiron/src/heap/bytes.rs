use crate::store::{problem, Change, PointKey, StoreError, StoreErrorKind, StoreGroup};

use super::{corrupt, object_key, Heap, Object, ObjectId};

const PAGE_BYTES: u32 = 4096;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Uint8View {
    pub buffer: ObjectId,
    pub offset: u32,
    pub length: u32,
}

impl Uint8View {
    pub(crate) const PAGE_BYTES: usize = PAGE_BYTES as usize;
}

impl<G: StoreGroup> Heap<'_, G> {
    pub(crate) fn allocate_array_buffer(&mut self, length: u32) -> Result<ObjectId, StoreError> {
        self.allocate_object(Object::ArrayBuffer(length))
    }

    pub fn allocate_uint8_array(&mut self, length: u32) -> Result<ObjectId, StoreError> {
        let buffer = self.allocate_array_buffer(length)?;
        self.allocate_uint8_view(buffer, 0, length)
    }

    pub(crate) fn allocate_uint8_view(
        &mut self,
        buffer: ObjectId,
        offset: u32,
        length: u32,
    ) -> Result<ObjectId, StoreError> {
        self.allocate_object(Object::Uint8Array(Uint8View {
            buffer,
            offset,
            length,
        }))
    }

    pub fn allocate_uint8_bytes(&mut self, bytes: &[u8]) -> Result<ObjectId, StoreError> {
        let length = u32::try_from(bytes.len())
            .map_err(|_| problem(StoreErrorKind::Storage, "byte array too large"))?;
        let id = self.allocate_uint8_array(length)?;
        self.initialize_uint8_bytes(id, bytes)?;
        Ok(id)
    }

    /// Copy an already validated source into a new backing buffer.
    pub(crate) fn copy_uint8_view(&mut self, source: Uint8View) -> Result<ObjectId, StoreError> {
        let id = self.allocate_uint8_array(source.length)?;
        let target = self.uint8_view(id)?;
        let mut address = source.offset;
        let end = address + source.length;
        let mut target_page = [0; Uint8View::PAGE_BYTES];
        let mut target_index = 0;
        let mut used = 0;
        while address < end {
            let source_page = self.read_page(source.buffer, address / PAGE_BYTES)?;
            let offset = (address % PAGE_BYTES) as usize;
            let available = ((end - address) as usize).min(Uint8View::PAGE_BYTES - offset);
            let mut copied = 0;
            while copied < available {
                let count = (available - copied).min(Uint8View::PAGE_BYTES - used);
                if let Some(page) = &source_page {
                    let start = offset + copied;
                    target_page[used..used + count].copy_from_slice(&page[start..start + count]);
                }
                copied += count;
                used += count;
                if used == Uint8View::PAGE_BYTES {
                    self.initialize_uint8_page(target, target_index, &target_page)?;
                    target_page.fill(0);
                    target_index += 1;
                    used = 0;
                }
            }
            address += available as u32;
        }
        if used != 0 {
            self.initialize_uint8_page(target, target_index, &target_page[..used])?;
        }
        Ok(id)
    }

    /// Initialize one page of a newly allocated whole view.
    pub(crate) fn initialize_uint8_page(
        &mut self,
        view: Uint8View,
        index: u32,
        bytes: &[u8],
    ) -> Result<(), StoreError> {
        let length = index
            .checked_mul(PAGE_BYTES)
            .and_then(|start| view.length.checked_sub(start))
            .map(|remaining| remaining.min(PAGE_BYTES) as usize);
        if view.offset != 0 || bytes.is_empty() || length != Some(bytes.len()) {
            return Err(corrupt("incorrect whole-view page initializer"));
        }
        if bytes.iter().any(|byte| *byte != 0) {
            let mut page = vec![0; Uint8View::PAGE_BYTES];
            page[..bytes.len()].copy_from_slice(bytes);
            self.stage(&[Change::Put(page_key(view.buffer, index), page)])?;
        }
        Ok(())
    }

    /// Bulk-fill a newly allocated, whole Uint8Array backing buffer.
    pub(crate) fn initialize_uint8_bytes(
        &mut self,
        id: ObjectId,
        bytes: &[u8],
    ) -> Result<(), StoreError> {
        let view = self.uint8_view(id)?;
        if view.offset != 0 || view.length as usize != bytes.len() {
            return Err(corrupt("incorrect whole-view initializer"));
        }
        for (index, chunk) in bytes.chunks(PAGE_BYTES as usize).enumerate() {
            self.initialize_uint8_page(view, index as u32, chunk)?;
        }
        Ok(())
    }

    pub fn uint8_subarray(
        &mut self,
        id: ObjectId,
        start: u32,
        end: u32,
    ) -> Result<ObjectId, StoreError> {
        let view = self.uint8_view(id)?;
        if start > end || end > view.length {
            return Err(problem(StoreErrorKind::Storage, "invalid subarray bounds"));
        }
        self.allocate_uint8_view(view.buffer, view.offset + start, end - start)
    }

    pub fn uint8_view(&mut self, id: ObjectId) -> Result<Uint8View, StoreError> {
        self.uint8_view_if_branded(id)?
            .ok_or_else(|| problem(StoreErrorKind::Storage, "receiver is not a Uint8Array"))
    }

    pub(crate) fn uint8_view_if_branded(
        &mut self,
        id: ObjectId,
    ) -> Result<Option<Uint8View>, StoreError> {
        let Object::Uint8Array(view) = self.object(id)? else {
            return Ok(None);
        };
        self.validate_uint8_view(view)?;
        Ok(Some(view))
    }

    pub(super) fn validate_uint8_view(&mut self, view: Uint8View) -> Result<(), StoreError> {
        let buffer_length = self.buffer_length(view.buffer)?;
        if view.offset > buffer_length || view.length > buffer_length - view.offset {
            return Err(corrupt("byte view extends beyond its buffer"));
        }
        Ok(())
    }

    pub fn buffer_length(&mut self, id: ObjectId) -> Result<u32, StoreError> {
        match self.object(id)? {
            Object::ArrayBuffer(length) => Ok(length),
            _ => Err(corrupt("invalid backing buffer reference")),
        }
    }

    pub fn uint8_length(&mut self, id: ObjectId) -> Result<u32, StoreError> {
        self.uint8_view(id).map(|view| view.length)
    }

    pub fn uint8_get(&mut self, id: ObjectId, index: u32) -> Result<Option<u8>, StoreError> {
        let view = self.uint8_view(id)?;
        if index >= view.length {
            return Ok(None);
        }
        self.uint8_view_byte(view, index).map(Some)
    }

    /// Read one byte using an in-range index and an already validated view.
    pub(crate) fn uint8_view_byte(
        &mut self,
        view: Uint8View,
        index: u32,
    ) -> Result<u8, StoreError> {
        let address = view
            .offset
            .checked_add(index)
            .filter(|_| index < view.length)
            .ok_or_else(|| corrupt("byte index extends beyond its view"))?;
        let page = self.read_page(view.buffer, address / PAGE_BYTES)?;
        Ok(page.map_or(0, |page| page[(address % PAGE_BYTES) as usize]))
    }

    pub fn uint8_set(&mut self, id: ObjectId, index: u32, byte: u8) -> Result<(), StoreError> {
        let view = self.uint8_view(id)?;
        if index >= view.length {
            return Ok(());
        }
        let address = view.offset + index;
        let page_number = address / PAGE_BYTES;
        let mut page = self
            .read_page(view.buffer, page_number)?
            .unwrap_or_else(|| vec![0; PAGE_BYTES as usize]);
        let slot = &mut page[(address % PAGE_BYTES) as usize];
        if *slot == byte {
            return Ok(());
        }
        *slot = byte;
        let key = page_key(view.buffer, page_number);
        let change = if page.iter().any(|byte| *byte != 0) {
            Change::Put(key, page)
        } else {
            Change::Delete(key)
        };
        self.stage(&[change])
    }

    pub fn uint8_bytes(&mut self, id: ObjectId) -> Result<Vec<u8>, StoreError> {
        let view = self.uint8_view(id)?;
        let mut result = Vec::new();
        result
            .try_reserve_exact(view.length as usize)
            .map_err(|_| problem(StoreErrorKind::Storage, "cannot allocate byte result"))?;
        let mut address = view.offset;
        let end = view.offset + view.length;
        while address < end {
            let offset = (address % PAGE_BYTES) as usize;
            let length = (end - address).min(PAGE_BYTES - offset as u32) as usize;
            if let Some(page) = self.read_page(view.buffer, address / PAGE_BYTES)? {
                result.extend_from_slice(&page[offset..offset + length]);
            } else {
                result.resize(result.len() + length, 0);
            }
            address += length as u32;
        }
        Ok(result)
    }

    fn read_page(&mut self, id: ObjectId, number: u32) -> Result<Option<Vec<u8>>, StoreError> {
        let page = self
            .group
            .read_bounded(&page_key(id, number), PAGE_BYTES as usize)?;
        if page
            .as_ref()
            .is_some_and(|page| page.len() != PAGE_BYTES as usize)
        {
            return Err(corrupt("invalid buffer page length"));
        }
        Ok(page)
    }
}

fn page_key(id: ObjectId, number: u32) -> PointKey {
    let mut point = object_key(id, 5);
    point.key.extend(number.to_be_bytes());
    point
}
