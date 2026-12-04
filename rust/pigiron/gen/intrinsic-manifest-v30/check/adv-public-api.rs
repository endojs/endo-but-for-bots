#![forbid(unsafe_code)]

use std::{any::TypeId, fmt::Debug, hash::Hash, marker::PhantomData};

use pigiron_intrinsic_manifest_v29 as previous;
use pigiron_intrinsic_manifest_v30 as current;

// Method lookup dereferences the receiver to use the fallback when the
// concrete type lacks a required bound. The check can then return a verdict.
trait RecordTraits {
    fn has_record_traits(self) -> bool;
}

impl<T> RecordTraits for &PhantomData<T> {
    fn has_record_traits(self) -> bool {
        false
    }
}

impl<T: Clone + Copy + Debug + Eq + PartialEq> RecordTraits for &&PhantomData<T> {
    fn has_record_traits(self) -> bool {
        true
    }
}

trait HashTrait {
    fn has_hash(self) -> bool;
}

impl<T> HashTrait for &PhantomData<T> {
    fn has_hash(self) -> bool {
        false
    }
}

impl<T: Hash> HashTrait for &&PhantomData<T> {
    fn has_hash(self) -> bool {
        true
    }
}

fn item_type<T: 'static>(_: T) -> TypeId {
    TypeId::of::<T>()
}

// check: INTRINSIC-OBJENUM-ID-1, INTRINSIC-OBJENUM-LIFT-1, INTRINSIC-OBJENUM-GRAPH-1, INTRINSIC-OBJENUM-OBJECT-1, INTRINSIC-OBJENUM-METHOD-1, INTRINSIC-OBJENUM-QUERY-1, INTRINSIC-OBJENUM-GLOBALS-1, INTRINSIC-OBJENUM-PROTECT-1
#[test]
fn public_api_preserves_types_traits_and_signatures() -> Result<(), &'static str> {
    if [
        (&&PhantomData::<current::Id>).has_record_traits(),
        (&&PhantomData::<current::Value>).has_record_traits(),
        (&&PhantomData::<current::Property>).has_record_traits(),
        (&&PhantomData::<current::OwnProperty>).has_record_traits(),
        (&&PhantomData::<current::Object>).has_record_traits(),
        (&&PhantomData::<current::GlobalValue>).has_record_traits(),
        (&&PhantomData::<current::Global>).has_record_traits(),
        (&&PhantomData::<current::Dispatch>).has_record_traits(),
        (&&PhantomData::<current::Key>).has_record_traits(),
        (&&PhantomData::<current::ScalarSlot>).has_record_traits(),
        (&&PhantomData::<current::SymbolId>).has_record_traits(),
        (&&PhantomData::<current::Id>).has_hash(),
        (&&PhantomData::<current::SymbolId>).has_hash(),
    ]
    .contains(&false)
    {
        return Err("specgraph assertion");
    }

    let _: &'static str = current::PROFILE;
    let _: fn(current::Id) -> &'static str = current::Id::name;
    let _: fn(previous::Id) -> current::Id = current::Id::from_v29;
    let _: fn(current::Id) -> Option<previous::Id> = current::Id::as_v29;
    let _: fn(previous::SymbolId) -> &'static str = current::SymbolId::name;
    let _: fn() -> &'static [current::Id] = current::objects;
    let _: fn(&str) -> Option<current::Id> = current::intrinsic;
    let _: fn(current::Id) -> &'static current::Object = current::object;
    let _: fn(current::Id, &[u16]) -> Option<&'static current::OwnProperty> = current::own_string;
    let _: fn(current::Id, previous::SymbolId) -> Option<&'static current::OwnProperty> =
        current::own_symbol;
    let _: fn(current::Id) -> Option<previous::ScalarSlot> = current::scalar_slot;
    let _: fn() -> &'static [current::Global] = current::initial_globals;
    let _: fn(&[u16]) -> bool = current::is_protected;
    let _: fn(&str) -> Option<previous::SymbolId> = current::symbol;
    let _: fn() -> &'static [previous::SymbolId] = current::symbols;

    if TypeId::of::<current::Dispatch>() != TypeId::of::<previous::Dispatch>()
        || TypeId::of::<current::Key>() != TypeId::of::<previous::Key>()
        || TypeId::of::<current::ScalarSlot>() != TypeId::of::<previous::ScalarSlot>()
        || TypeId::of::<current::SymbolId>() != TypeId::of::<previous::SymbolId>()
        || item_type(current::symbol) != item_type(previous::symbol)
        || item_type(current::symbols) != item_type(previous::symbols)
    {
        return Err("specgraph assertion");
    }
    Ok(())
}
