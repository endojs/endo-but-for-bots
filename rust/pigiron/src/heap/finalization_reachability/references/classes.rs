//! Candidate directions for class metadata. The local decoder does not know
//! whether a method or field belongs to the installed lifecycle prefix.
use super::super::classes::{FieldKey, PrivateSlot, Role};
use super::{LocalFact, LocalNode, Obj, Strong};
use crate::heap::continuation::SuspensionId;

fn owner_node(id: SuspensionId) -> LocalNode {
    match id {
        SuspensionId::Async(id) | SuspensionId::AsyncGenerator(id) => LocalNode::Continuation(id.0),
        SuspensionId::Generator(generator) => Obj(generator),
    }
}

pub(super) fn project(facts: &mut Vec<LocalFact>, role: Role) {
    match role {
        Role::Constructor { owner, class } => {
            facts.push(Strong(Obj(owner), Obj(class.prototype)));
            facts.push(Strong(Obj(owner), Obj(class.scope)));
        }
        Role::Member { owner, member } => {
            facts.push(Strong(Obj(owner), Obj(member.constructor)));
        }
        Role::ElementArrow { owner, constructor } => {
            facts.push(Strong(Obj(owner), Obj(constructor)));
        }
        Role::Builder { owner, builder } => {
            facts.push(Strong(
                owner_node(owner.suspension),
                Obj(builder.constructor),
            ));
        }
        Role::Heritage { owner, scope, .. } => {
            facts.push(Strong(owner_node(owner.suspension), Obj(scope)));
        }
        Role::BuilderOwner { .. } | Role::HeritageOwner { .. } => {}
        Role::FieldKey {
            constructor, key, ..
        } => {
            if let FieldKey::Symbol(key) = key {
                facts.push(Strong(Obj(constructor), key.into()));
            }
        }
        Role::PrivateScope { scope, authority } => {
            facts.push(Strong(Obj(scope), Obj(authority.constructor)));
        }
        Role::PrivateMethod {
            scope, callable, ..
        } => {
            facts.push(Strong(Obj(scope), Obj(callable)));
        }
        Role::PrivateElement {
            receiver,
            scope,
            element,
            ..
        } => {
            let from = receiver.into();
            facts.push(Strong(from, Obj(scope)));
            if let PrivateSlot::Field(Some(value)) = element {
                facts.push(Strong(from, value.into()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::local_references;
    use super::*;
    use crate::heap::{
        classes::{class_builder_owner_key, ClassBuilderOwner},
        finalization_reachability::PROFILE,
        private_classes::{private_element_key, PrivateElement},
        ObjectId, Value,
    };

    #[test]
    fn receiver_owns_its_field_and_scope_but_reverse_builder_owns_nothing() {
        let id = |word: u64| ObjectId::read(&word.to_be_bytes()).unwrap();
        let (scope, receiver, held) = (id(1), id(3), id(4));
        let key = private_element_key(&Value::Object(receiver), scope, 0, PROFILE).unwrap();
        let bytes = PrivateElement::Field(Value::Object(held)).encode();
        assert_eq!(
            local_references(&key, &bytes).unwrap().unwrap(),
            [
                Strong(Obj(receiver), Obj(scope)),
                Strong(Obj(receiver), Obj(held))
            ]
        );
        let key = class_builder_owner_key(id(2));
        let reverse = ClassBuilderOwner {
            kind: 1,
            id: 5,
            slot: 0,
        }
        .encode();
        assert_eq!(local_references(&key, &reverse).unwrap(), Some(Vec::new()));
    }
}
