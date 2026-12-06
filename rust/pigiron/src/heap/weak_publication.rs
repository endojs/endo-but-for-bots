//! Profile 67 dirty weak entries and their typed references.

mod async_generator_slots;
mod callable;
#[cfg(test)]
mod callable_tests;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
pub(crate) mod eligibility;
mod finalization;
mod frame_slots;
mod function_slots;
mod generator_slots;
mod staged_execution;

use std::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

use crate::{
    compiler::{ScriptProfile, ScriptProgram},
    program_wire::{self, code_key, MAX_BYTES},
    store::{PointKey, Space, StoreError},
};

use super::{
    bigint_wrapper, corrupt, decode_admitted_object, decode_value_for_profile, map_iterator,
    object_key, property, set, string_iterator,
    string_object::{self, CHUNK_UNITS},
    symbol::{self, SymbolKind, SymbolMeta, SYMBOL_META_BYTES},
    weak::{self, MAP_FRAME_BYTES, MAP_MEMBERSHIP, MAP_VALUE, SET_MEMBERSHIP},
    DynamicSymbolId, Native, Object, ObjectId, Value, OBJECT_ALLOCATION_KEY,
};

/// Keep typed identities and framing from staging, never arbitrary payloads.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum DirtyPoint {
    Invalid(StoreError),
    Entry {
        width: usize,
        value: Option<Reference>,
    },
    Deleted,
    Object {
        weak: bool,
        registry: bool,
    },
    Symbol(DynamicSymbolId),
    CollectionCursor,
    CallableCompanion(ObjectId, callable::Companion),
    ExecutionCompanion(staged_execution::Companion),
    ScalarCompanion(ObjectId, ScalarCompanion),
    Edges(Vec<Reference>),
    Finalization(finalization::Point),
    #[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
    Eligibility {
        present: bool,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum ScalarCompanion {
    BigIntData(Result<(), StoreError>),
    StringCursor,
    Chunk {
        source: bool,
        index: u32,
        width: Option<usize>,
    },
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Reference {
    Object(ObjectId),
    Scope(ObjectId),
    Symbol(DynamicSymbolId),
    ByteOut(ObjectId, u32),
}

impl Reference {
    fn from_value(value: Value) -> Option<Self> {
        match value {
            Value::Object(id) => Some(Self::Object(id)),
            Value::DynamicSymbol(id) => Some(Self::Symbol(id)),
            Value::Native(Native::ByteOut { identity, tag }) => Some(Self::ByteOut(identity, tag)),
            _ => None,
        }
    }

    fn decode(profile: ScriptProfile, bytes: &[u8]) -> Result<Option<Self>, StoreError> {
        // Strings and BigInts can fill a point. They have no outgoing edge.
        if matches!(bytes, [6 | 0x0c, ..] | [7, 8, ..]) {
            decode_value_for_profile(bytes, profile).map(Self::from_value)
        } else {
            Ok(None)
        }
    }
}

/// Summarize a staged point after profile-local framing validation succeeds.
pub(crate) fn summarize(
    profile: ScriptProfile,
    key: &PointKey,
    record: Option<&[u8]>,
) -> Option<DirtyPoint> {
    if !profile.has_weak_collections() {
        return None;
    }
    #[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
    if profile == ScriptProfile::FinalizationRegistry69 && eligibility::is_point(key) {
        return Some(DirtyPoint::Eligibility {
            present: record.is_some(),
        });
    }
    if let Some(point) = finalization::summarize(profile, key, record) {
        return Some(DirtyPoint::Finalization(point));
    }
    if key.space == Space::Execution {
        if let Some(point) = staged_execution::summarize(key, record) {
            return Some(point);
        }
        if let Some(point) = callable::summarize(profile, key, record) {
            return Some(point);
        }
        if let Some(owner) = key
            .key
            .strip_prefix(bigint_wrapper::WRAPPER_PREFIX)
            .and_then(|id| ObjectId::read(id).ok())
        {
            let result = record
                .ok_or_else(|| corrupt("missing BigIntData"))
                .and_then(bigint_wrapper::validate_slot);
            return Some(DirtyPoint::ScalarCompanion(
                owner,
                ScalarCompanion::BigIntData(result),
            ));
        }
        return symbol::dirty_symbol_id(&key.key).map(DirtyPoint::Symbol);
    }
    if key.space != Space::Heap {
        return None;
    }
    let [prefix, rest @ ..] = key.key.as_slice() else {
        return None;
    };
    if weak::is_entry_prefix(*prefix) {
        return Some(match record {
            None => DirtyPoint::Deleted,
            Some(record) => match summarize_entry(profile, *prefix, record) {
                Ok(entry) => entry,
                Err(error) => DirtyPoint::Invalid(error),
            },
        });
    }
    if matches!(*prefix, map_iterator::CURSOR_PREFIX | set::CURSOR) && rest.len() == 8 {
        return Some(DirtyPoint::CollectionCursor);
    }
    let scalar = match (*prefix, rest) {
        (string_iterator::CURSOR_PREFIX, owner) if owner.len() == 8 => {
            Some((owner, ScalarCompanion::StringCursor))
        }
        (string_object::STRING_DATA_PREFIX | string_iterator::SOURCE_PREFIX, rest)
            if rest.len() == 12 =>
        {
            Some((
                &rest[..8],
                ScalarCompanion::Chunk {
                    source: *prefix == string_iterator::SOURCE_PREFIX,
                    index: u32::from_be_bytes(rest[8..].try_into().expect("checked chunk key")),
                    width: record.map(<[u8]>::len),
                },
            ))
        }
        _ => None,
    };
    if let Some((owner, companion)) = scalar {
        if let Ok(owner) = ObjectId::read(owner) {
            return Some(DirtyPoint::ScalarCompanion(owner, companion));
        }
    }
    let record = record?;
    if *prefix == 1 && rest.len() == 8 {
        return Some(DirtyPoint::Object {
            weak: matches!(record.first(), Some(&weak::MAP_TAG | &weak::SET_TAG)),
            registry: profile.includes(ScriptProfile::FinalizationRegistry68)
                && record.first() == Some(&super::FINALIZATION_REGISTRY_TAG),
        });
    }
    let mut edges = Vec::new();
    let decoded = match (*prefix, rest) {
        (property::PROTOTYPE_PREFIX, [_, _, _, _, _, _, _, _]) => {
            Reference::decode(profile, record).map(|edge| edges.extend(edge))
        }
        (
            property::STRING_PROPERTY_PREFIX
            | property::SYMBOL_PREFIX
            | property::DYNAMIC_SYMBOL_PREFIX,
            [_, _, _, _, _, _, _, _, ..],
        ) => property::native_reference_fields(record, profile).and_then(|(first, second)| {
            edges.extend(Reference::decode(profile, first)?);
            edges.extend(Reference::decode(profile, second)?);
            if *prefix == property::DYNAMIC_SYMBOL_PREFIX {
                edges.push(Reference::Symbol(DynamicSymbolId::read(&rest[8..])?));
            }
            Ok(())
        }),
        (super::indexed_map::ENTRY_PREFIX, address) if address.len() > 16 => {
            super::indexed_map::decode_entry_fields(record).and_then(|(_, value)| {
                edges.extend(Reference::decode(profile, &address[16..])?);
                edges.extend(Reference::decode(profile, value)?);
                Ok(())
            })
        }
        (super::set::MEMBER, address) if address.len() > 16 => {
            Reference::decode(profile, &address[16..]).map(|edge| edges.extend(edge))
        }
        (6, [_, _, _, _, _, _, _, _]) => property::native_reference_fields(record, profile)
            .and_then(|(first, second)| {
                edges.extend(Reference::decode(profile, first)?);
                edges.extend(Reference::decode(profile, second)?);
                Ok(())
            }),
        _ => return None,
    };
    match decoded {
        Ok(()) if edges.is_empty() => None,
        Ok(()) => Some(DirtyPoint::Edges(edges)),
        Err(error) => Some(DirtyPoint::Invalid(error)),
    }
}

fn summarize_entry(
    profile: ScriptProfile,
    prefix: u8,
    record: &[u8],
) -> Result<DirtyPoint, StoreError> {
    let (width, value) = match prefix {
        MAP_MEMBERSHIP => (weak::map_width(record)? as usize, None),
        MAP_VALUE => (record.len(), Reference::decode(profile, record)?),
        SET_MEMBERSHIP => (0, None),
        _ => unreachable!("matched weak collection prefix"),
    };
    Ok(DirtyPoint::Entry { width, value })
}

fn companion(key: &PointKey, prefix: u8) -> PointKey {
    let mut other = key.clone();
    other.key[0] = prefix;
    other
}

struct Proof<'a, R, L> {
    profile: ScriptProfile,
    read: R,
    length: L,
    dirty_objects: BTreeSet<ObjectId>,
    dirty_symbols: BTreeSet<DynamicSymbolId>,
    dirty_closures: BTreeSet<ObjectId>,
    scope_bindings: BTreeMap<ObjectId, Vec<&'a Result<Reference, StoreError>>>,
    promise_frontier: Option<u64>,
    staged_execution: staged_execution::StagedExecution,
    edges: BTreeMap<ObjectId, Vec<&'a DirtyPoint>>,
    collection_cursors: BTreeMap<ObjectId, BTreeSet<u8>>,
    scalar_companions: BTreeMap<ObjectId, Vec<&'a ScalarCompanion>>,

    programs: BTreeMap<[u8; 32], Rc<ScriptProgram>>,
    grants: BTreeSet<(u64, [u8; 32])>,
    headers: BTreeMap<ObjectId, Object>,
    symbols: BTreeMap<DynamicSymbolId, SymbolMeta>,
    checked: BTreeSet<Reference>,
    pending: Vec<Reference>,
    object_frontier: Option<u64>,
    symbol_frontier: Option<u64>,
}

impl<'a, R, L> Proof<'a, R, L>
where
    R: FnMut(&PointKey, usize) -> Result<Option<Vec<u8>>, StoreError>,
    L: FnMut(&PointKey) -> Result<Option<usize>, StoreError>,
{
    fn require(&mut self, key: &PointKey, max: usize) -> Result<Vec<u8>, StoreError> {
        (self.read)(key, max)?.ok_or_else(|| corrupt("missing weak reference companion"))
    }

    /// Decode each immutable executable at most once within this publication.
    fn program(&mut self, artifact: [u8; 32]) -> Result<Rc<ScriptProgram>, StoreError> {
        if let Some(program) = self.programs.get(&artifact) {
            return Ok(Rc::clone(program));
        }
        let bytes = self.require(&code_key(&artifact), MAX_BYTES)?;
        let program = Rc::new(super::profile_publication::artifact(
            &artifact,
            &bytes,
            self.profile,
        )?);
        self.programs.insert(artifact, Rc::clone(&program));
        Ok(program)
    }

    fn check_grant(
        &mut self,
        home: u64,
        global: ObjectId,
        artifact: [u8; 32],
    ) -> Result<(), StoreError> {
        if self.grants.contains(&(home, artifact)) {
            return Ok(());
        }
        let program = self.program(artifact)?;
        let source = program
            .source_digest()
            .ok_or_else(|| corrupt("missing weak reference source digest"))?;
        let guest = if let Some(bytes) = (self.read)(&super::compartment::guest_key(home), 8)? {
            let receiver = ObjectId::read(&bytes)?;
            let record = self.require(&object_key(receiver, super::compartment::RECEIVER), 17)?;
            let brand = super::GuestCompartment::decode(&record)?;
            if brand.id != home
                || brand.global != global
                || receiver == global
                || !matches!(self.header(receiver)?, Object::Ordinary)
            {
                return Err(corrupt("invalid weak reference guest Compartment"));
            }
            true
        } else {
            false
        };
        let key = program_wire::compartment_grant_key(home, &source, guest);
        if self.require(&key, 32)?.as_slice() != artifact {
            return Err(corrupt(
                "weak reference executable is not admitted in its compartment",
            ));
        }
        self.grants.insert((home, artifact));
        Ok(())
    }

    fn frontier(&mut self, key: &PointKey) -> Result<u64, StoreError> {
        super::u64_record(&self.require(key, 8)?)
    }

    fn check_object_id(&mut self, id: ObjectId) -> Result<(), StoreError> {
        let frontier = match self.object_frontier {
            Some(frontier) => frontier,
            None => {
                let frontier = self.frontier(&PointKey {
                    space: Space::Allocation,
                    key: OBJECT_ALLOCATION_KEY.to_vec(),
                })?;
                self.object_frontier = Some(frontier);
                frontier
            }
        };
        if id.nonzero().is_none() || u64::from_be_bytes(id.to_bytes()) > frontier {
            return Err(corrupt("weak reference exceeds object allocation frontier"));
        }
        Ok(())
    }

    fn object_exists(&mut self, id: ObjectId) -> Result<(), StoreError> {
        self.check_object_id(id)?;
        if !matches!(
            (self.length)(&object_key(id, 1))?,
            Some(1..=pigiron_proxy_record::MAX_RECORD_BYTES)
        ) {
            return Err(corrupt("missing or oversized weak object header"));
        }
        Ok(())
    }

    fn header(&mut self, id: ObjectId) -> Result<Object, StoreError> {
        if let Some(object) = self.headers.get(&id) {
            return Ok(*object);
        }
        self.check_object_id(id)?;
        let record = self.require(&object_key(id, 1), pigiron_proxy_record::MAX_RECORD_BYTES)?;
        let object = decode_admitted_object(&record, self.profile)?;
        self.headers.insert(id, object);
        if self.dirty_objects.contains(&id)
            && matches!(object, Object::Proxy(_) | Object::ProxyRevoker)
        {
            self.proxy_edges(&record)?;
        }
        Ok(object)
    }

    fn symbol(&mut self, id: DynamicSymbolId) -> Result<SymbolMeta, StoreError> {
        if let Some(meta) = self.symbols.get(&id) {
            return Ok(*meta);
        }
        let frontier = match self.symbol_frontier {
            Some(frontier) => frontier,
            None => {
                let frontier = self.frontier(&symbol::counter_key())?;
                self.symbol_frontier = Some(frontier);
                frontier
            }
        };
        if id.get() > frontier {
            return Err(corrupt("weak reference exceeds Symbol allocation frontier"));
        }
        let key = symbol::symbol_metadata_key(id);
        let meta = SymbolMeta::decode(&self.require(&key, SYMBOL_META_BYTES)?)?;
        self.symbols.insert(id, meta);
        Ok(meta)
    }

    fn proxy_edges(&mut self, record: &[u8]) -> Result<(), StoreError> {
        use pigiron_proxy_record::{ObjectReference, ProxyRecord};
        use pigiron_proxy_slots::{ProxyLinks, RevokerSlot};

        let mut enroll = |reference| {
            let edge = match reference {
                ObjectReference::Heap(id) => Reference::Object(id.into()),
                ObjectReference::ByteOut { identity, tag } => {
                    Reference::ByteOut(identity.into(), tag)
                }
                ObjectReference::Intrinsic(name) => {
                    super::proxy::intrinsic_reference(self.profile, name)?;
                    return Ok(());
                }
            };
            self.pending.push(edge);
            Ok(())
        };
        match super::proxy::decode(record)? {
            ProxyRecord::Proxy(slots) => {
                if let ProxyLinks::Live { target, handler } = slots.links {
                    enroll(target)?;
                    enroll(handler)?;
                }
            }
            ProxyRecord::Revoker(RevokerSlot::Active(id)) => {
                enroll(ObjectReference::Heap(id))?;
            }
            ProxyRecord::Revoker(RevokerSlot::Inactive) => {}
        }
        Ok(())
    }

    fn collection_cursor(&mut self, id: ObjectId) -> Result<(), StoreError> {
        let dirty_owner = self.dirty_objects.contains(&id);
        let dirty_cursors = self.collection_cursors.remove(&id);
        if !dirty_owner && dirty_cursors.is_none() {
            return Ok(());
        }
        let prefix = match self.header(id)? {
            Object::MapIterator(_) => Some(map_iterator::CURSOR_PREFIX),
            Object::SetIterator(_) => Some(set::CURSOR),
            _ => None,
        };
        if dirty_cursors
            .is_some_and(|cursors| cursors.into_iter().any(|cursor| Some(cursor) != prefix))
        {
            return Err(corrupt("collection cursor with wrong owner brand"));
        }
        match prefix {
            Some(map_iterator::CURSOR_PREFIX) => {
                let record = self.require(&object_key(id, map_iterator::CURSOR_PREFIX), 17)?;
                if let Some(cursor) = map_iterator::MapIteratorCursor::decode(&record)? {
                    if !matches!(
                        self.header(cursor.map)?,
                        Object::IndexedMap(metadata) if cursor.next <= metadata.next
                    ) {
                        return Err(corrupt("invalid Map Iterator target or position"));
                    }
                    self.pending.push(Reference::Object(cursor.map));
                }
            }
            Some(set::CURSOR) => {
                let record = self.require(&object_key(id, set::CURSOR), 17)?;
                if let Some(cursor) = set::SetIteratorCursor::decode(&record)? {
                    if !matches!(
                        self.header(cursor.set)?,
                        Object::Set(metadata) if cursor.next <= metadata.next
                    ) {
                        return Err(corrupt("invalid Set Iterator target or position"));
                    }
                    self.pending.push(Reference::Object(cursor.set));
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn scalar_companions(&mut self, id: ObjectId) -> Result<(), StoreError> {
        let dirty_owner = self.dirty_objects.contains(&id);
        let companions = self.scalar_companions.remove(&id).unwrap_or_default();
        if !dirty_owner && companions.is_empty() {
            return Ok(());
        }
        let object = self.header(id)?;
        let cursor = if matches!(object, Object::StringIterator) {
            let record = self.require(
                &object_key(id, string_iterator::CURSOR_PREFIX),
                string_iterator::MAX_CURSOR_BYTES,
            )?;
            string_iterator::Cursor::decode(&record)?
        } else {
            None
        };
        let (length, first) = match object {
            Object::String(length) => (length, 0),
            Object::StringIterator => cursor
                .as_ref()
                .map_or((0, 0), |cursor| (cursor.length, cursor.first_chunk())),
            _ => (0, 0),
        };
        let range = first..length.div_ceil(CHUNK_UNITS);
        let mut chunk_count = 0;
        let mut has_bigint_data = false;
        for companion in companions {
            match companion {
                ScalarCompanion::BigIntData(result) if matches!(object, Object::BigIntWrapper) => {
                    result.clone()?;
                    has_bigint_data = true;
                }
                ScalarCompanion::StringCursor if matches!(object, Object::StringIterator) => {}
                ScalarCompanion::Chunk {
                    source,
                    index,
                    width,
                } if matches!(object, Object::StringIterator) && *source
                    || matches!(object, Object::String(_)) && !source =>
                {
                    if range.contains(index) {
                        let expected = (length - index * CHUNK_UNITS).min(CHUNK_UNITS) as usize * 2;
                        if *width != Some(expected) {
                            return Err(corrupt("missing or malformed weak String chunk"));
                        }
                        chunk_count += 1;
                    } else if width.is_some() {
                        return Err(corrupt("weak String chunk outside its backing range"));
                    }
                }
                _ => return Err(corrupt("scalar companion with wrong owner brand")),
            }
        }
        // Each staged in-range chunk has a distinct index and exact width.
        // A count proves new backing coverage without probing missing rows.
        if dirty_owner && chunk_count != range.len() {
            return Err(corrupt("missing staged weak String chunks"));
        }
        if matches!(object, Object::BigIntWrapper)
            && !has_bigint_data
            && !matches!(
                (self.length)(&bigint_wrapper::wrapper_key(id))?,
                Some(2..=bigint_wrapper::MAX_SLOT_BYTES)
            )
        {
            return Err(corrupt("missing or oversized weak BigIntData"));
        }
        if let Some(cursor) = cursor
            .filter(|cursor| cursor.offset < cursor.length && (!dirty_owner || cursor.offset > 0))
        {
            let chunk = cursor.offset / CHUNK_UNITS;
            let right = self.string_source_chunk(id, cursor.length, chunk)?;
            if cursor.offset > 0
                && string_iterator::is_trailing(string_iterator::unit(&right, cursor.offset))
            {
                let previous = cursor.offset - 1;
                let left = if previous / CHUNK_UNITS == chunk {
                    right
                } else {
                    self.string_source_chunk(id, cursor.length, previous / CHUNK_UNITS)?
                };
                if string_iterator::is_leading(string_iterator::unit(&left, previous)) {
                    return Err(corrupt(
                        "weak String Iterator cursor splits a surrogate pair",
                    ));
                }
            }
        }
        Ok(())
    }

    fn string_source_chunk(
        &mut self,
        id: ObjectId,
        length: u32,
        index: u32,
    ) -> Result<Vec<u8>, StoreError> {
        let width = (length - index * CHUNK_UNITS).min(CHUNK_UNITS) as usize * 2;
        let bytes = self.require(&string_iterator::chunk_key(id, index), width)?;
        if bytes.len() != width {
            return Err(corrupt("malformed weak String Iterator source chunk"));
        }
        Ok(bytes)
    }

    fn enroll_dirty_edges(&mut self, id: ObjectId) -> Result<(), StoreError> {
        if let Some(edges) = self.edges.remove(&id) {
            for point in edges {
                match point {
                    DirtyPoint::Edges(edges) => self.pending.extend(edges),
                    DirtyPoint::Invalid(error) => return Err(error.clone()),
                    _ => unreachable!("indexed object edges"),
                }
            }
        }
        Ok(())
    }

    fn close(
        &mut self,
        mut read_previous: impl FnMut(&PointKey, usize) -> Result<Option<Vec<u8>>, StoreError>,
    ) -> Result<(), StoreError> {
        if !self.pending.is_empty() {
            self.staged_execution
                .index_previous_activations(&mut read_previous)?;
        }
        while let Some(reference) = self.pending.pop() {
            if !self.checked.insert(reference) {
                continue;
            }
            match reference {
                Reference::Object(id) => {
                    if self.profile.includes(ScriptProfile::FinalizationRegistry68)
                        && matches!(self.header(id)?, Object::DerivedScope)
                    {
                        return Err(corrupt("private scope in finalization reference"));
                    }
                    if self.dirty_objects.contains(&id) {
                        let object = self.header(id)?;
                        self.callable_companions(id, object)?;
                        match object {
                            Object::DerivedScope => {
                                return Err(corrupt("private scope in weak collection reference"));
                            }
                            Object::Generator(status) => self.generator_slots(id, status)?,
                            Object::AsyncGenerator => self.async_generator_slots(id)?,
                            Object::Uint8Array(view) => {
                                if !matches!(self.header(view.buffer)?, Object::ArrayBuffer(length) if view.fits_buffer(length))
                                {
                                    return Err(corrupt("invalid weak reference view buffer"));
                                }
                                self.pending.push(Reference::Object(view.buffer));
                            }
                            Object::ArrayIterator(_) => {
                                let record = self.require(
                                    &object_key(id, super::array_iterator::CURSOR_PREFIX),
                                    9 + super::value::MAX_REFERENCE_BYTES,
                                )?;
                                if let Some(cursor) =
                                    super::array_iterator::ArrayIteratorCursor::decode(
                                        &record,
                                        self.profile,
                                    )?
                                {
                                    self.pending.extend(Reference::from_value(cursor.receiver));
                                }
                            }
                            Object::SymbolWrapper => {
                                let record = self.require(
                                    &symbol::symbol_wrapper_key(id),
                                    super::value::MAX_REFERENCE_BYTES,
                                )?;
                                self.pending
                                    .extend(Reference::from_value(symbol::wrapper_slot(
                                        &record,
                                        self.profile,
                                    )?));
                            }
                            _ => {}
                        }
                    } else if !self.headers.contains_key(&id) {
                        // Existing identities start with a length-only existence
                        // check. Open their bodies only to validate staged changes.
                        self.object_exists(id)?;
                    }
                    if self.dirty_closures.remove(&id) && !self.dirty_objects.contains(&id) {
                        let object = self.header(id)?;
                        self.closure_companion(id, object)?;
                    }
                    self.staged_execution(id, &mut read_previous)?;
                    self.collection_cursor(id)?;
                    self.scalar_companions(id)?;
                    self.enroll_dirty_edges(id)?;
                }
                Reference::Scope(id) => {
                    self.closure_scope(id)?;
                    if let Some(bindings) = self.scope_bindings.remove(&id) {
                        for binding in bindings {
                            self.pending.push(*binding.as_ref().map_err(Clone::clone)?);
                        }
                    }
                }
                Reference::Symbol(id) => {
                    let meta = self.symbol(id)?;
                    if self.dirty_symbols.contains(&id) {
                        let expected = (meta.kind != SymbolKind::FreshAbsent).then(|| meta.width());
                        if (self.length)(&symbol::symbol_text_key(id))? != expected {
                            return Err(corrupt("missing or mismatched weak Symbol text"));
                        }
                    }
                }
                Reference::ByteOut(id, tag) => {
                    if self.dirty_objects.contains(&id)
                        || self.profile.includes(ScriptProfile::FinalizationRegistry68)
                    {
                        if !matches!(self.header(id)?, Object::Function) {
                            return Err(corrupt("invalid weak ByteOut identity"));
                        }
                    } else {
                        self.object_exists(id)?;
                    }
                    let home = self.require(&super::promise::endowment_home_key(id, tag), 8)?;
                    let home = super::u64_record(&home)?;
                    let global = self.require(&super::compartment_key(home), 8)?;
                    let global = ObjectId::read(&global)?;
                    if !matches!(self.header(global)?, Object::Ordinary) {
                        return Err(corrupt("invalid weak ByteOut compartment"));
                    }
                    self.pending.push(Reference::Object(global));
                }
            }
        }
        Ok(())
    }
}

// req: WEAK67-DURABLE-1
pub(crate) fn validate<'a>(
    profile: ScriptProfile,
    delta: impl IntoIterator<Item = (&'a PointKey, &'a DirtyPoint)>,
    read: impl FnMut(&PointKey, usize) -> Result<Option<Vec<u8>>, StoreError>,
    length: impl FnMut(&PointKey) -> Result<Option<usize>, StoreError>,
    read_previous: impl FnMut(&PointKey, usize) -> Result<Option<Vec<u8>>, StoreError>,
) -> Result<(), StoreError> {
    validate_with_mode(profile, delta, read, length, read_previous, false)
}

fn validate_with_mode<'a>(
    profile: ScriptProfile,
    delta: impl IntoIterator<Item = (&'a PointKey, &'a DirtyPoint)>,
    read: impl FnMut(&PointKey, usize) -> Result<Option<Vec<u8>>, StoreError>,
    length: impl FnMut(&PointKey) -> Result<Option<usize>, StoreError>,
    mut read_previous: impl FnMut(&PointKey, usize) -> Result<Option<Vec<u8>>, StoreError>,
    complete: bool,
) -> Result<(), StoreError> {
    let mut proof = Proof {
        profile,
        read,
        length,
        dirty_objects: BTreeSet::new(),
        dirty_symbols: BTreeSet::new(),
        dirty_closures: BTreeSet::new(),
        scope_bindings: BTreeMap::new(),
        promise_frontier: None,
        staged_execution: staged_execution::StagedExecution::default(),
        edges: BTreeMap::new(),
        collection_cursors: BTreeMap::new(),
        scalar_companions: BTreeMap::new(),
        programs: BTreeMap::new(),
        grants: BTreeSet::new(),
        headers: BTreeMap::new(),
        symbols: BTreeMap::new(),
        checked: BTreeSet::new(),
        pending: Vec::new(),
        object_frontier: None,
        symbol_frontier: None,
    };
    let mut entries = BTreeMap::new();
    let mut finalization = Vec::new();
    #[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
    let mut eligibility = Vec::new();
    let mut changed_headers = Vec::new();
    for (key, point) in delta {
        #[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
        if let DirtyPoint::Eligibility { present } = point {
            if profile != ScriptProfile::FinalizationRegistry69 {
                return Err(corrupt("eligibility edit outside cleanup profile"));
            }
            eligibility.push((key, *present));
            continue;
        }
        if let DirtyPoint::Finalization(point) = point {
            finalization.push((key, point));
            continue;
        }
        if let DirtyPoint::Symbol(id) = point {
            proof.dirty_symbols.insert(*id);
            continue;
        }
        if let DirtyPoint::ExecutionCompanion(companion) = point {
            proof.staged_execution.insert(*companion);
            continue;
        }
        if let DirtyPoint::CallableCompanion(owner, companion) = point {
            match companion {
                callable::Companion::Closure => {
                    proof.dirty_closures.insert(*owner);
                }
                callable::Companion::Binding(binding) => {
                    proof
                        .scope_bindings
                        .entry(*owner)
                        .or_default()
                        .push(binding);
                }
            }
            continue;
        }
        if let DirtyPoint::ScalarCompanion(owner, companion) = point {
            proof
                .scalar_companions
                .entry(*owner)
                .or_default()
                .push(companion);
            continue;
        }
        let prefix = key.key[0];
        if weak::is_entry_prefix(prefix) {
            if let DirtyPoint::Invalid(error) = point {
                return Err(error.clone());
            }
            entries.insert(key.clone(), point);
        } else {
            let (owner, _) = weak::address(&key.key)?;
            if let DirtyPoint::Object { weak, registry } = point {
                proof.dirty_objects.insert(owner);
                if profile.includes(ScriptProfile::FinalizationRegistry68) {
                    changed_headers.push((owner, *registry));
                }
                if *weak {
                    proof.pending.push(Reference::Object(owner));
                }
            } else if matches!(point, DirtyPoint::CollectionCursor) {
                proof
                    .collection_cursors
                    .entry(owner)
                    .or_default()
                    .insert(prefix);
            } else {
                proof.edges.entry(owner).or_default().push(point);
            }
        }
    }

    for (key, point) in &entries {
        let prefix = key.key[0];
        if let DirtyPoint::Entry { value, .. } = point {
            let (owner, suffix) = weak::address(&key.key)?;
            let reference = Reference::from_value(weak::decode_key(profile, suffix)?);
            let valid_owner = match proof.header(owner)? {
                Object::WeakSet => prefix == SET_MEMBERSHIP,
                Object::WeakMap => prefix != SET_MEMBERSHIP,
                _ => false,
            };
            if !valid_owner {
                return Err(corrupt("weak entry with wrong owner brand"));
            }
            proof.pending.push(Reference::Object(owner));
            if let Some(reference) = reference {
                if let Reference::Symbol(id) = reference {
                    if proof.symbol(id)?.kind == SymbolKind::Registered {
                        return Err(corrupt("registered Symbol in weak collection key"));
                    }
                }
                proof.pending.push(reference);
            }
            proof.pending.extend(value);
        }
        if prefix == SET_MEMBERSHIP {
            continue;
        }
        let (membership, payload) = if prefix == MAP_MEMBERSHIP {
            (key.clone(), companion(key, MAP_VALUE))
        } else {
            let membership = companion(key, MAP_MEMBERSHIP);
            if entries.contains_key(&membership) {
                continue;
            }
            (membership, key.clone())
        };
        let declared = match entries.get(&membership) {
            Some(DirtyPoint::Entry { width, .. }) => Some(*width),
            Some(DirtyPoint::Deleted) => None,
            None => (proof.read)(&membership, MAP_FRAME_BYTES)?
                .as_deref()
                .map(weak::map_width)
                .transpose()?
                .map(|width| width as usize),
            _ => unreachable!("validated entry summary"),
        };
        let actual = match entries.get(&payload) {
            Some(DirtyPoint::Entry { width, .. }) => Some(*width),
            Some(DirtyPoint::Deleted) => None,
            None => (proof.length)(&payload)?,
            _ => unreachable!("validated entry summary"),
        };
        if declared != actual {
            return Err(corrupt("missing or mismatched WeakMap Value"));
        }
    }

    #[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
    if profile == ScriptProfile::FinalizationRegistry69 {
        proof.eligibility(&finalization, eligibility, &mut read_previous)?;
    }
    proof.finalization(finalization, changed_headers, &mut read_previous, complete)?;
    proof.close(read_previous)
}

pub(crate) use finalization::{is_image_point, ImageProof};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        heap::{encode_value, Heap, ObjectKind},
        store::{
            Change, MemoryStore, NextHead, Publication, Store, StoreErrorKind, StoreGroup,
            WEAK_COLLECTIONS_FORMAT,
        },
    };

    fn publish(group: impl StoreGroup, revision: &str) -> Publication {
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: WEAK_COLLECTIONS_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[],
        )
    }

    fn exercise(store: &impl Store) {
        let mut group = store.begin(None).unwrap();
        group.enable_weak_collections_format().unwrap();
        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        let owner = heap.allocate(ObjectKind::WeakMap).unwrap();
        let key = heap.allocate(ObjectKind::Ordinary).unwrap();
        let value = heap.allocate(ObjectKind::Ordinary).unwrap();
        let child = heap.allocate(ObjectKind::Ordinary).unwrap();
        let weak_key = heap.weak_key(&Value::Object(key)).unwrap().unwrap();
        let peer = [u16::from(b'p')];
        heap.set_property(value, &peer, &Value::Object(child))
            .unwrap();
        heap.set_property(child, &peer, &Value::Object(value))
            .unwrap();
        heap.weak_set(owner, &weak_key, &Value::Object(value))
            .unwrap();
        group.finish_delivery().unwrap();

        let entry = |prefix, object, id| {
            let mut key = object_key(object, prefix);
            key.key.extend(encode_value(&Value::Object(id)));
            key
        };
        let membership = entry(MAP_MEMBERSHIP, owner, key);
        let payload = entry(MAP_VALUE, owner, key);
        let allocation = PointKey {
            space: Space::Allocation,
            key: OBJECT_ALLOCATION_KEY.to_vec(),
        };
        let missing = ObjectId::from_bytes(500u64.to_be_bytes());
        let malformed_payload = Change::Put(payload.clone(), encode_value(&Value::Object(missing)));
        group.begin_delivery().unwrap();
        // Both pair rows and an allocation from this delivery must be rolled back.
        Heap::new(&mut group)
            .allocate(ObjectKind::Ordinary)
            .unwrap();
        group
            .stage(
                &[
                    Change::Delete(membership.clone()),
                    malformed_payload.clone(),
                ],
                &[],
            )
            .unwrap();
        group.discard_delivery().unwrap();
        assert!(matches!(publish(group, "valid"), Publication::Committed(_)));
        let head = store.snapshot().unwrap().unwrap();
        assert_eq!(
            store
                .read(&head, &[membership.clone(), payload.clone(), allocation])
                .unwrap(),
            [
                Some(9u32.to_be_bytes().to_vec()),
                Some(encode_value(&Value::Object(value))),
                Some(child.to_bytes().to_vec())
            ],
        );

        let bad_byteout = encode_value(&Value::Native(Native::ByteOut {
            identity: child,
            tag: 7,
        }));
        let fresh_symbol = DynamicSymbolId::new(1).unwrap();
        let mut symbol_membership = object_key(owner, MAP_MEMBERSHIP);
        symbol_membership
            .key
            .extend(encode_value(&Value::DynamicSymbol(fresh_symbol)));
        let symbol_payload = companion(&symbol_membership, MAP_VALUE);
        for changes in [
            vec![Change::Delete(membership.clone())],
            vec![Change::Delete(payload.clone())],
            vec![Change::Put(membership.clone(), 1u32.to_be_bytes().to_vec())],
            vec![
                Change::Put(
                    membership.clone(),
                    (bad_byteout.len() as u32).to_be_bytes().to_vec(),
                ),
                Change::Put(payload.clone(), bad_byteout),
            ],
            vec![
                Change::Put(symbol::counter_key(), fresh_symbol.to_bytes().to_vec()),
                Change::Put(
                    symbol::symbol_metadata_key(fresh_symbol),
                    vec![1, 0, 0, 0, 1],
                ),
                Change::Put(symbol_membership, 1u32.to_be_bytes().to_vec()),
                Change::Put(symbol_payload, vec![0]),
            ],
            vec![malformed_payload],
            vec![
                Change::Put(
                    entry(MAP_MEMBERSHIP, child, key),
                    1u32.to_be_bytes().to_vec(),
                ),
                Change::Put(entry(MAP_VALUE, child, key), vec![0]),
            ],
            vec![Change::Put(entry(SET_MEMBERSHIP, owner, key), vec![1])],
            vec![
                Change::Put(
                    entry(MAP_MEMBERSHIP, owner, missing),
                    1u32.to_be_bytes().to_vec(),
                ),
                Change::Put(entry(MAP_VALUE, owner, missing), vec![0]),
            ],
            vec![
                Change::Put(membership.clone(), 9u32.to_be_bytes().to_vec()),
                Change::Put(
                    super::super::property_key(value, &peer),
                    encode_value(&Value::Object(missing)),
                ),
                Change::Put(payload.clone(), encode_value(&Value::Object(value))),
            ],
        ] {
            let mut group = store.begin(Some("valid")).unwrap();
            group.stage_group(&changes).unwrap();
            let result = publish(group, "invalid");
            assert!(
                matches!(result, Publication::Failed(error) if error.kind == StoreErrorKind::Corrupt)
            );
            assert_eq!(store.snapshot().unwrap(), Some(head.clone()));
        }

        let mut group = store.begin(Some("valid")).unwrap();
        group
            .stage_group(&[Change::Delete(membership), Change::Delete(payload)])
            .unwrap();
        assert!(matches!(
            publish(group, "deleted"),
            Publication::Committed(_)
        ));
    }

    #[test]
    fn weak_publication_preserves_old_object_and_payload_bodies() {
        let profile = ScriptProfile::from_id(67).unwrap();
        let owner = ObjectId::from_bytes(1u64.to_be_bytes());
        let old_key = ObjectId::from_bytes(2u64.to_be_bytes());
        let mut membership = object_key(owner, MAP_MEMBERSHIP);
        membership.key.extend(encode_value(&Value::Object(old_key)));
        let payload = companion(&membership, MAP_VALUE);
        let frame = 1u32.to_be_bytes();
        let membership_point = summarize(profile, &membership, Some(&frame)).unwrap();
        let payload_point = summarize(profile, &payload, Some(&[0])).unwrap();
        let allocation = PointKey {
            space: Space::Allocation,
            key: OBJECT_ALLOCATION_KEY.to_vec(),
        };
        let owner_header = object_key(owner, 1);
        let key_header = object_key(old_key, 1);
        for include_new_payload in [true, false] {
            let mut points = vec![(&membership, &membership_point)];
            if include_new_payload {
                points.push((&payload, &payload_point));
            }
            let mut body_reads = Vec::new();
            let mut length_reads = Vec::new();
            validate(
                profile,
                points,
                |key, _| {
                    body_reads.push(key.clone());
                    if *key == owner_header {
                        Ok(Some(vec![weak::MAP_TAG]))
                    } else if *key == allocation {
                        Ok(Some(old_key.to_bytes().to_vec()))
                    } else {
                        panic!("unexpected body read: {key:?}")
                    }
                },
                |key| {
                    length_reads.push(key.clone());
                    Ok(Some(1))
                },
                |key, _| panic!("unexpected committed body read: {key:?}"),
            )
            .unwrap();
            assert_eq!(body_reads, [allocation.clone(), owner_header.clone()]);
            let expected_length_reads = if include_new_payload {
                vec![key_header.clone()]
            } else {
                vec![payload.clone(), key_header.clone()]
            };
            assert_eq!(length_reads, expected_length_reads);
        }
    }

    fn exercise_iterator_companions(store: &impl Store) {
        for (map, prefix) in [
            (false, set::CURSOR),
            (true, super::super::map_iterator::CURSOR_PREFIX),
        ] {
            for case in [
                "wrong owner",
                "wrong target",
                "beyond frontier",
                "missing",
                "at frontier",
                "exhausted",
            ] {
                let previous = store.snapshot().unwrap();
                let mut group = store
                    .begin(previous.as_ref().map(|head| head.revision.as_str()))
                    .unwrap();
                if previous.is_none() {
                    group.enable_weak_collections_format().unwrap();
                }
                group.begin_delivery().unwrap();
                let mut heap = Heap::new(&mut group);
                let weak = heap.allocate(ObjectKind::WeakSet).unwrap();
                let ordinary = heap.allocate(ObjectKind::Ordinary).unwrap();
                let target = heap
                    .allocate(if map {
                        ObjectKind::Map
                    } else {
                        ObjectKind::Set
                    })
                    .unwrap();
                let iterator = if case == "wrong owner" {
                    ordinary
                } else if map {
                    heap.allocate_map_iterator(
                        super::super::map_iterator::MapIterationKind::Key,
                        target,
                    )
                    .unwrap()
                } else {
                    heap.allocate_set_iterator(super::super::set::SetIterationKind::Value, target)
                        .unwrap()
                };
                let key = heap.weak_key(&Value::Object(iterator)).unwrap().unwrap();
                heap.weak_add(weak, &key).unwrap();
                let cursor = object_key(iterator, prefix);
                let change = match case {
                    "missing" => Change::Delete(cursor),
                    "exhausted" => Change::Put(cursor, vec![0]),
                    _ => {
                        let mut bytes = vec![1];
                        bytes.extend(u64::from(case == "beyond frontier").to_be_bytes());
                        bytes.extend(
                            if case == "wrong target" {
                                ordinary
                            } else {
                                target
                            }
                            .to_bytes(),
                        );
                        Change::Put(cursor, bytes)
                    }
                };
                group.stage(&[change], &[]).unwrap();
                group.finish_delivery().unwrap();
                let result = publish(group, &format!("{map}-{case}"));
                if matches!(case, "at frontier" | "exhausted") {
                    assert!(
                        matches!(result, Publication::Committed(_)),
                        "{case}: {result:?}"
                    );
                } else {
                    assert!(
                        matches!(&result, Publication::Failed(error) if error.kind == StoreErrorKind::Corrupt),
                        "{map} {case}: {result:?}",
                    );
                    assert_eq!(store.snapshot().unwrap(), previous);
                }
            }
        }
    }

    fn exercise_scalar_companions(store: &impl Store) {
        use super::super::{bigint_wrapper, string_iterator, string_object, BigInt};

        for case in [
            "missing StringData",
            "wrong StringData width",
            "missing source",
            "split source",
            "missing BigIntData",
            "wrong BigIntData",
            "valid",
        ] {
            let mut group = store.begin(None).unwrap();
            group.enable_weak_collections_format().unwrap();
            group.begin_delivery().unwrap();
            let mut heap = Heap::new(&mut group);
            let weak = heap.allocate(ObjectKind::WeakSet).unwrap();
            let text = heap.allocate_string_object(&[0xd83d, 0xde00]).unwrap();
            let iter = heap.allocate_string_iterator(&[0xd83d, 0xde00]).unwrap();
            let bigint = heap
                .allocate_bigint_wrapper(&BigInt::from_payload(&[0]).unwrap())
                .unwrap();
            for id in [text, iter, bigint] {
                let key = heap.weak_key(&Value::Object(id)).unwrap().unwrap();
                heap.weak_add(weak, &key).unwrap();
            }
            let chunk_key = |owner, prefix| {
                let mut key = object_key(owner, prefix);
                key.key.extend(0u32.to_be_bytes());
                key
            };
            let changes = match case {
                "missing StringData" => vec![Change::Delete(chunk_key(
                    text,
                    string_object::STRING_DATA_PREFIX,
                ))],
                "wrong StringData width" => vec![Change::Put(
                    chunk_key(text, string_object::STRING_DATA_PREFIX),
                    vec![0, 0],
                )],
                "missing source" => vec![Change::Delete(chunk_key(
                    iter,
                    string_iterator::SOURCE_PREFIX,
                ))],
                "split source" => vec![Change::Put(
                    object_key(iter, string_iterator::CURSOR_PREFIX),
                    vec![1, 0, 0, 0, 2, 0, 0, 0, 1],
                )],
                "missing BigIntData" => vec![Change::Delete(bigint_wrapper::wrapper_key(bigint))],
                "wrong BigIntData" => {
                    vec![Change::Put(bigint_wrapper::wrapper_key(bigint), vec![0])]
                }
                _ => vec![],
            };
            group.stage(&changes, &[]).unwrap();
            group.finish_delivery().unwrap();
            let result = publish(group, case);
            if case == "valid" {
                assert!(matches!(result, Publication::Committed(_)), "{result:?}");
            } else {
                assert!(
                    matches!(&result, Publication::Failed(error) if error.kind == StoreErrorKind::Corrupt),
                    "{case}: {result:?}",
                );
                assert!(store.snapshot().unwrap().is_none());
            }
        }
    }

    #[test]
    fn memory_weak_publication_checks_scalar_companions() {
        exercise_scalar_companions(&MemoryStore::new());
    }

    #[test]
    fn memory_weak_publication_checks_iterator_companions() {
        exercise_iterator_companions(&MemoryStore::new());
    }

    #[test]
    fn memory_weak_publication_preserves_sealed_cycles_and_rejects_broken_pairs() {
        exercise(&MemoryStore::new());
    }

    #[cfg(feature = "native-sqlite")]
    #[test]
    fn sqlite_weak_publication_preserves_sealed_cycles_and_rejects_broken_pairs() {
        use std::{fs, time::SystemTime};

        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let nonce = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("pigiron-weak-67-{}-{nonce}", std::process::id()));
        fs::create_dir(&path).unwrap();
        let _cleanup = Cleanup(path.clone());
        exercise(
            &crate::sqlite::SqliteStore::open_weak_collections(path.join("test.sqlite")).unwrap(),
        );
        exercise_iterator_companions(
            &crate::sqlite::SqliteStore::open_weak_collections(path.join("iterators.sqlite"))
                .unwrap(),
        );
        exercise_scalar_companions(
            &crate::sqlite::SqliteStore::open_weak_collections(path.join("scalars.sqlite"))
                .unwrap(),
        );
    }
}
