//! Persistent compartment provisioning and trusted admission.

use crate::realm_manifest::GlobalValue;

use crate::{
    compiler::ScriptProfile,
    heap::{GuestCompartment, Heap, ObjectId, ObjectKind, OwnProperty, Value},
    program_wire::{self, CompiledArtifact, ProgramError},
    store::{problem, Change, PointKey, Space, StoreError, StoreErrorKind, StoreGroup},
};

use super::{
    compartment_global, compartment_key, corrupt, global_identity_key, key_units,
    realm::{intrinsic_for_profile, manifest_value},
    Stop, Vm, VmResult,
};

const CONSTRUCTOR_PROPERTIES: u64 = 3;

pub(super) fn install_initial_globals(
    heap: &mut Heap<'_, impl StoreGroup>,
    global: ObjectId,
    profile: ScriptProfile,
) -> Result<(), StoreError> {
    let constructor = heap.allocate(ObjectKind::Function)?;
    for (name, value) in [
        ("length", Value::Number(0.0)),
        ("name", Value::from("Compartment")),
        (
            "prototype",
            intrinsic_for_profile(profile, "Compartment.prototype"),
        ),
    ] {
        define_initial(heap, constructor, name, &value, false)?;
    }
    heap.prevent_extensions(constructor)?;
    heap.install_compartment_constructor(constructor)?;

    for binding in profile.manifest().initial_globals() {
        let value = match binding.value {
            GlobalValue::Static(value) => manifest_value(value),
            GlobalValue::CompartmentGlobal => Value::Object(global),
            GlobalValue::CompartmentConstructor => Value::Object(constructor),
        };
        if !heap.define_data_property(
            global,
            &key_units(binding.name),
            &value,
            binding.writable,
            binding.enumerable,
            binding.configurable,
        )? {
            return Err(corrupt("fresh manifest global descriptor was rejected"));
        }
    }
    Ok(())
}

fn define_initial(
    heap: &mut Heap<'_, impl StoreGroup>,
    object: ObjectId,
    name: &str,
    value: &Value,
    mutable: bool,
) -> Result<(), StoreError> {
    if !heap.define_data_property(object, &key_units(name), value, mutable, mutable, mutable)? {
        return Err(corrupt("fresh compartment descriptor was rejected"));
    }
    Ok(())
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn create_guest_compartment(
        &mut self,
        endowments: &[(String, Value)],
        prototype: Option<&Value>,
    ) -> VmResult<Value> {
        let allocation = PointKey {
            space: Space::Allocation,
            key: b"script-compartment".to_vec(),
        };
        let mut next = match self.heap.group().read_bounded(&allocation, 8)? {
            Some(bytes) => {
                let last = u64::from_be_bytes(
                    bytes
                        .try_into()
                        .map_err(|_| corrupt("invalid compartment allocation counter"))?,
                );
                if last == 0 {
                    return Err(corrupt("zero compartment allocation counter").into());
                }
                last - 1
            }
            None => u64::MAX,
        };
        let id = loop {
            if next == 0 {
                return Err(Stop::Resource("compartment identity"));
            }
            self.charge(1)?;
            if compartment_global(self.heap.group(), next)?.is_none() {
                if guest_receiver_id(self.heap.group(), next)?.is_some() {
                    return Err(corrupt("orphaned guest compartment index").into());
                }
                break next;
            }
            next -= 1;
        };

        self.charge(3 + CONSTRUCTOR_PROPERTIES)?;
        self.charge_units(self.profile.manifest().initial_globals().len())?;
        self.charge_units(endowments.len())?;
        let receiver = self.heap.allocate(ObjectKind::Ordinary)?;
        let global = self.heap.allocate(ObjectKind::Ordinary)?;
        install_initial_globals(&mut self.heap, global, self.profile)?;
        for (name, value) in endowments {
            define_initial(&mut self.heap, global, name, value, true)?;
        }
        self.heap.install_compartment_receiver(
            receiver,
            GuestCompartment { id, global },
            vec![
                Change::Put(allocation, id.to_be_bytes().to_vec()),
                Change::Put(guest_key(id), receiver.to_bytes().to_vec()),
                Change::Put(compartment_key(id), global.to_bytes().to_vec()),
                Change::Put(global_identity_key(global), vec![1]),
            ],
        )?;
        self.install_native_prototype(receiver, prototype, "Compartment.prototype")?;
        Ok(Value::Object(receiver))
    }
}

impl<G: StoreGroup> Heap<'_, G> {
    pub(crate) fn compartment_receiver(
        &mut self,
        receiver: ObjectId,
    ) -> Result<Option<GuestCompartment>, StoreError> {
        let Some(record) = self.read_compartment_receiver(receiver)? else {
            return Ok(None);
        };
        let group = self.group();
        if guest_receiver_id(group, record.id)? != Some(receiver)
            || compartment_global(group, record.id)? != Some(record.global)
            || group
                .read_bounded(&global_identity_key(record.global), 1)?
                .as_deref()
                != Some(&[1])
        {
            return Err(corrupt("inconsistent guest compartment indexes"));
        }
        Ok(Some(record))
    }
}

fn guest_key(compartment: u64) -> PointKey {
    PointKey {
        space: Space::Root,
        key: [b"script-guest/".as_slice(), &compartment.to_be_bytes()].concat(),
    }
}

fn guest_receiver_id(
    group: &mut impl StoreGroup,
    compartment: u64,
) -> Result<Option<ObjectId>, StoreError> {
    group
        .read_bounded(&guest_key(compartment), 8)?
        .as_deref()
        .map(ObjectId::read)
        .transpose()
}

pub(crate) fn is_guest_compartment(
    group: &mut impl StoreGroup,
    compartment: u64,
) -> Result<bool, StoreError> {
    let Some(receiver) = guest_receiver_id(group, compartment)? else {
        return Ok(false);
    };
    if Heap::new(group)
        .compartment_receiver(receiver)?
        .is_none_or(|record| record.id != compartment)
    {
        return Err(corrupt(
            "guest compartment index lacks its matching receiver",
        ));
    }
    Ok(true)
}

/// Admit an artifact into the guest Compartment stored in an explicit own data
/// property of an existing compartment's global. This operates at a host safe
/// point and uses the receiver's persisted brand to identify the target.
pub fn admit_guest_compartment(
    group: &mut impl StoreGroup,
    parent: u64,
    binding: &str,
    artifact: &CompiledArtifact,
) -> Result<(), ProgramError> {
    if !program_wire::execution_profile(group)?.has_bindings() {
        return Err(program_wire::WireError::Incompatible.into());
    }
    let parent = compartment_global(group, parent)?.ok_or(ProgramError::Ungranted)?;
    let mut heap = Heap::new(group);
    let property = heap.own_property(parent, &key_units(binding))?;
    let Some(
        OwnProperty::Data(Value::Object(receiver))
        | OwnProperty::DataDescriptor {
            value: Value::Object(receiver),
            ..
        },
    ) = property
    else {
        return Err(invalid_target());
    };
    let target = heap
        .compartment_receiver(receiver)?
        .ok_or_else(invalid_target)?;
    program_wire::install_guest_artifact(group, target.id, artifact)
}

fn invalid_target() -> ProgramError {
    problem(
        StoreErrorKind::Conflict,
        "binding does not hold a guest compartment",
    )
    .into()
}
