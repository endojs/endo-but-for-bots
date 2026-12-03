use crate::store::{problem, Change, PointKey, StoreError, StoreErrorKind, StoreGroup};

use super::{corrupt, object_key, Heap, Object, ObjectId};

pub(super) const PAGE_BYTES: u32 = 4096;
pub(super) const PAGE_TAG: u8 = 5;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Uint8View {
    pub buffer: ObjectId,
    pub offset: u32,
    pub length: u32,
}

impl Uint8View {
    pub(crate) const PAGE_BYTES: usize = PAGE_BYTES as usize;

    pub(super) fn fits_buffer(self, length: u32) -> bool {
        self.offset <= length && self.length <= length - self.offset
    }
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
        if !view.fits_buffer(buffer_length) {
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
        self.set_uint8_view_byte(view, index, byte)
    }

    /// Write one byte using an in-range index and an already validated view.
    pub(crate) fn set_uint8_view_byte(
        &mut self,
        view: Uint8View,
        index: u32,
        byte: u8,
    ) -> Result<(), StoreError> {
        let address = view
            .offset
            .checked_add(index)
            .filter(|_| index < view.length)
            .ok_or_else(|| corrupt("byte index extends beyond its view"))?;
        let page_number = address / PAGE_BYTES;
        let mut page = self
            .read_page(view.buffer, page_number)?
            .unwrap_or_else(|| vec![0; PAGE_BYTES as usize]);
        let slot = &mut page[(address % PAGE_BYTES) as usize];
        if *slot == byte {
            return Ok(());
        }
        *slot = byte;
        self.stage_uint8_page(view.buffer, page_number, page)
    }

    /// Copy a fitting range between already validated views, like memmove.
    pub(crate) fn copy_uint8_range(
        &mut self,
        target: Uint8View,
        offset: u32,
        source: Uint8View,
    ) -> Result<(), StoreError> {
        if offset > target.length || source.length > target.length - offset {
            return Err(corrupt("byte copy extends beyond its target view"));
        }
        let destination = target.offset + offset;
        let same_buffer = target.buffer == source.buffer;
        if same_buffer && destination == source.offset {
            return Ok(());
        }
        let backwards = same_buffer
            && destination > source.offset
            && destination < source.offset + source.length;
        let mut start = destination;
        let mut end = start + source.length;
        let mut bytes = [0; Uint8View::PAGE_BYTES];
        while start < end {
            let edge = if backwards { end - 1 } else { start };
            let page_number = edge / PAGE_BYTES;
            let page_start = page_number * PAGE_BYTES;
            let first = start.max(page_start);
            let page_offset = first - page_start;
            let count = (end - first).min(PAGE_BYTES - page_offset);
            let last = first + count;
            let count = count as usize;

            // Read the entire source slice for this page before any write.
            // Its interval spans at most two adjacent source pages.
            let mut address = source.offset + (first - destination);
            let mut remaining = &mut bytes[..count];
            while !remaining.is_empty() {
                let within_page = (address % PAGE_BYTES) as usize;
                let copied = remaining.len().min(Uint8View::PAGE_BYTES - within_page);
                let chunk = &mut remaining[..copied];
                if let Some(page) = self.read_page(source.buffer, address / PAGE_BYTES)? {
                    chunk.copy_from_slice(&page[within_page..within_page + copied]);
                } else {
                    chunk.fill(0);
                }
                address += copied as u32;
                remaining = &mut remaining[copied..];
            }

            let begin = page_offset as usize;
            let range = begin..begin + count;
            let copied = &bytes[..count];
            match self.read_page(target.buffer, page_number)? {
                Some(mut page) if page[range.clone()] != *copied => {
                    page[range].copy_from_slice(copied);
                    self.stage_uint8_page(target.buffer, page_number, page)?;
                }
                None if copied.iter().any(|byte| *byte != 0) => {
                    let mut page = vec![0; Uint8View::PAGE_BYTES];
                    page[range].copy_from_slice(copied);
                    self.stage_uint8_page(target.buffer, page_number, page)?;
                }
                _ => {}
            }

            if backwards {
                end = first;
            } else {
                start = last;
            }
        }
        Ok(())
    }

    fn stage_uint8_page(
        &mut self,
        buffer: ObjectId,
        page_number: u32,
        page: Vec<u8>,
    ) -> Result<(), StoreError> {
        let key = page_key(buffer, page_number);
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

    /// Read one fixed-width buffer page. An absent page represents zero bytes.
    pub(crate) fn read_page(
        &mut self,
        id: ObjectId,
        number: u32,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        let page = self
            .group
            .read_bounded(&page_key(id, number), PAGE_BYTES as usize)?;
        if let Some(bytes) = &page {
            check_page_length(bytes)?;
        }
        Ok(page)
    }
}

fn page_key(id: ObjectId, number: u32) -> PointKey {
    let mut point = object_key(id, PAGE_TAG);
    point.key.extend(number.to_be_bytes());
    point
}

pub(super) fn check_page_length(page: &[u8]) -> Result<(), StoreError> {
    if page.len() != PAGE_BYTES as usize {
        return Err(corrupt("invalid buffer page length"));
    }
    Ok(())
}
