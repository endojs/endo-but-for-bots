//! JSON text validation, materialization and synchronous reviver processing.

use super::*;
use crate::heap::encoded_value_width;
use crate::store::{problem, StoreErrorKind};
use crate::vm::native::argument;
use pigiron_json_text_parser::{Error, Event, Kind, Parser, StringToken};

enum Parent {
    Object {
        id: ObjectId,
        name: Option<Vec<u16>>,
    },
    Array {
        id: ObjectId,
        index: u32,
    },
}

fn allocation() -> Stop {
    problem(StoreErrorKind::Storage, "JSON allocation failed").into()
}

fn parser_result<T>(result: Result<T, Error>, depth_stop: &'static str) -> VmResult<T> {
    result.map_err(|error| match error {
        Error::Syntax { .. } => Stop::SYNTAX_ERROR,
        Error::DepthLimit { .. } => Stop::Resource(depth_stop),
        Error::InputLimit => Stop::Resource("string-code-units"),
        Error::Allocation => allocation(),
        Error::Fuel => Stop::Fuel,
    })
}

impl<G: StoreGroup> Vm<'_, G> {
    fn json_event<'a>(
        &mut self,
        parser: &mut Parser<'a>,
        depth_stop: &'static str,
    ) -> VmResult<Option<Event<'a>>> {
        let next = parser.advance(&mut self.fuel.remaining);
        self.fuel.consumed = self.fuel.initial - self.fuel.remaining;
        parser_result(next, depth_stop)
    }

    fn validate_json(&mut self, text: &[u16]) -> VmResult<usize> {
        let frames = self.json_usage.remaining_frames();
        let affordable = self.json_usage.remaining_bytes() / 128;
        let stop = if frames <= affordable {
            "json-frames"
        } else {
            "json-live-bytes"
        };
        let mut parser = parser_result(Parser::new(text, frames.min(affordable) as u32), stop)?;
        let mut depth = 0;
        let mut maximum = 0;
        while let Some(event) = self.json_event(&mut parser, stop)? {
            match event.kind {
                Kind::StartObject | Kind::StartArray => {
                    self.charge(1)?;
                    depth += 1;
                    maximum = maximum.max(depth);
                }
                Kind::EndObject | Kind::EndArray => {
                    self.charge(1)?;
                    depth -= 1;
                }
                _ => {}
            }
        }
        Ok(maximum)
    }

    fn decode_json_token(&mut self, token: StringToken<'_>) -> VmResult<Vec<u16>> {
        let result = token.decode(&mut self.fuel.remaining);
        self.fuel.consumed = self.fuel.initial - self.fuel.remaining;
        match parser_result(result, "json-frames")? {
            Cow::Owned(units) => Ok(units),
            Cow::Borrowed(units) => {
                self.charge_units(units.len())?;
                let mut copy = Vec::new();
                copy.try_reserve_exact(units.len())
                    .map_err(|_| allocation())?;
                copy.extend_from_slice(units);
                Ok(copy)
            }
        }
    }

    fn json_number(&mut self, token: &[u16]) -> VmResult<Value> {
        self.json_usage.reserve_bytes(token.len())?;
        self.charge(token.len() as u64)?;
        let mut ascii = String::new();
        ascii
            .try_reserve_exact(token.len())
            .map_err(|_| allocation())?;
        for unit in token {
            // The text leaf accepted a JSON Number token, whose grammar is entirely ASCII.
            ascii.push(char::from(*unit as u8));
        }
        self.charge(token.len() as u64)?;
        let number = ascii
            .parse()
            .map_err(|_| invalid_code("invalid validated JSON number"))?;
        self.json_usage.release_bytes(token.len());
        Ok(Value::Number(number))
    }

    fn attach_json_value(&mut self, parent: &mut Parent, value: &Value) -> VmResult<()> {
        let (id, name) = match parent {
            Parent::Object { id, name } => (
                *id,
                name.take()
                    .ok_or_else(|| invalid_code("JSON member without a name"))?,
            ),
            Parent::Array { id, index } => {
                self.charge(1)?;
                let width = index.checked_ilog10().unwrap_or(0) as usize + 1;
                self.json_usage.reserve_key(1, width)?;
                let name = key_units(&index.to_string());
                *index += 1;
                (*id, name)
            }
        };
        let width = name.len();
        self.charge(1)?;
        let defined = self.try_define_own_data_property(
            &Value::Object(id),
            &PropertyKey::String(name),
            value,
            self.json_usage.remaining_bytes(),
        )?;
        if !defined {
            return Err(invalid_code(
                "fresh JSON container rejected a data property",
            ));
        }
        self.json_usage.release_key(1, width);
        Ok(())
    }

    fn materialize_json(&mut self, text: &[u16], depth: usize) -> VmResult<Value> {
        let mut parser = parser_result(Parser::new(text, depth as u32), "json-frames")?;
        let mut parents: Vec<Parent> = Vec::new();
        for _ in 0..depth {
            self.json_usage.reserve_frame()?;
        }
        parents.try_reserve_exact(depth).map_err(|_| allocation())?;
        let mut root = None;
        while let Some(event) = self.json_event(&mut parser, "json-frames")? {
            let mut opened = None;
            let value = match event.kind {
                Kind::StartObject | Kind::StartArray => {
                    self.charge(1)?; // Open the materializer frame.
                    self.charge(1)?; // Allocate the guest object.
                    let id = if event.kind == Kind::StartObject {
                        let id = self.heap.allocate(ObjectKind::Ordinary)?;
                        opened = Some(Parent::Object { id, name: None });
                        id
                    } else {
                        let id = self.heap.allocate_array(0)?;
                        opened = Some(Parent::Array { id, index: 0 });
                        id
                    };
                    Value::Object(id)
                }
                Kind::EndObject | Kind::EndArray => {
                    self.charge(1)?;
                    parents
                        .pop()
                        .ok_or_else(|| invalid_code("unexpected JSON container end"))?;
                    continue;
                }
                Kind::MemberName(token) => {
                    let Some(Parent::Object { name, .. }) = parents.last_mut() else {
                        return Err(invalid_code("JSON member outside object"));
                    };
                    self.json_usage
                        .reserve_key(1, token.decoded_len() as usize)?;
                    *name = Some(self.decode_json_token(token)?);
                    continue;
                }
                Kind::String(token) => {
                    self.json_usage
                        .reserve_bytes(1 + 2 * token.decoded_len() as usize)?;
                    Value::String(self.decode_json_token(token)?)
                }
                Kind::Number(token) => self.json_number(token)?,
                Kind::True => Value::Bool(true),
                Kind::False => Value::Bool(false),
                Kind::Null => Value::Null,
            };
            if !matches!(value, Value::String(_)) {
                self.json_usage.reserve_bytes(encoded_value_width(&value))?;
            }
            if let Some(parent) = parents.last_mut() {
                let width = encoded_value_width(&value);
                self.attach_json_value(parent, &value)?;
                self.json_usage.release_bytes(width);
            } else {
                root = Some(value);
            }
            if let Some(parent) = opened {
                parents.push(parent);
            }
        }
        for _ in 0..depth {
            self.json_usage.release_frame();
        }
        root.ok_or_else(|| invalid_code("validated JSON produced no root"))
    }

    // req: JSON-PARSE-1, JSON-REVIVER-1, JSON-WORK-1
    pub(in crate::vm) fn json_parse(&mut self, args: &[Value]) -> VmResult<Value> {
        let text = self.json_to_string(argument(args, 0))?;
        let depth = self.validate_json(&text)?;
        let value = self.materialize_json(&text, depth)?;
        self.json_usage.release_bytes(1 + 2 * text.len());
        drop(text);
        let reviver = argument(args, 1);
        self.charge(1)?;
        if !self.is_callable(reviver)? {
            return Ok(value);
        }
        self.json_revive(value, reviver)
    }
}

enum Children {
    Elements { next: u64, length: u64 },
    Names(std::vec::IntoIter<PropertyKey>),
}

struct Visit {
    holder: Value,
    key: PropertyKey,
    captured: Value,
}

struct ReviverFrame {
    visit: Visit,
    children: Children,
}

impl<G: StoreGroup> Vm<'_, G> {
    fn read_json_visit(&mut self, holder: Value, key: PropertyKey) -> VmResult<Visit> {
        self.charge(1)?;
        let captured = self.json_get(&holder, &key)?;
        Ok(Visit {
            holder,
            key,
            captured,
        })
    }

    fn invoke_reviver(&mut self, visit: Visit, reviver: &Value) -> VmResult<(PropertyKey, Value)> {
        let key_argument = self.json_key_argument(&visit.key)?;
        let args = [key_argument, visit.captured];
        let result = self.json_call(&visit.holder, reviver, &args)?;
        for arg in &args {
            self.json_release_value(arg);
        }
        Ok((visit.key, result))
    }

    fn json_revive(&mut self, value: Value, reviver: &Value) -> VmResult<Value> {
        self.charge(1)?;
        let holder = Value::Object(self.heap.allocate(ObjectKind::Ordinary)?);
        let root = PropertyKey::String(Vec::new());
        self.charge(1)?;
        self.json_define_root(&holder, &root, &value)?;
        self.json_release_value(&value);
        drop(value);
        let mut next_visit = Some(self.read_json_visit(holder, root)?);
        let mut frames: Vec<ReviverFrame> = Vec::new();
        loop {
            let completed = if let Some(visit) = next_visit.take() {
                if is_object(&visit.captured) {
                    self.json_usage.reserve_frame()?;
                    self.charge(1)?;
                    let children = if self.is_array(&visit.captured)? {
                        Children::Elements {
                            next: 0,
                            length: self.json_length(&visit.captured)?,
                        }
                    } else {
                        Children::Names(self.json_snapshot(&visit.captured)?.into_iter())
                    };
                    frames.try_reserve(1).map_err(|_| allocation())?;
                    frames.push(ReviverFrame { visit, children });
                    None
                } else {
                    Some(self.invoke_reviver(visit, reviver)?)
                }
            } else {
                let frame = frames
                    .last_mut()
                    .ok_or_else(|| invalid_code("missing JSON reviver frame"))?;
                let key = match &mut frame.children {
                    Children::Elements { next, length } if *next < *length => {
                        self.charge(1)?;
                        let key = self.json_index_key(*next)?;
                        *next += 1;
                        Some(key)
                    }
                    Children::Elements { .. } => None,
                    Children::Names(keys) => keys.next(),
                };
                if let Some(key) = key {
                    // Container values are identities, so this copy has fixed width.
                    next_visit = Some(self.read_json_visit(frame.visit.captured.clone(), key)?);
                    None
                } else {
                    let finished = frames.pop().expect("active JSON reviver frame");
                    let result = self.invoke_reviver(finished.visit, reviver)?;
                    self.charge(1)?;
                    self.json_usage.release_frame();
                    Some(result)
                }
            };
            if let Some((key, value)) = completed {
                let Some(parent) = frames.last() else {
                    return Ok(value);
                };
                let target = &parent.visit.captured;
                let allowance = self.json_usage.remaining_bytes();
                self.charge(1)?;
                if value == Value::Undefined {
                    self.try_delete_binding_property(target, &key, allowance)?;
                } else {
                    self.try_define_own_data_property(target, &key, &value, allowance)?;
                }
                self.json_release_value(&value);
                let PropertyKey::String(units) = key else {
                    return Err(invalid_code("non-String JSON reviver key"));
                };
                match parent.children {
                    Children::Names(_) => self.json_usage.release_key(1, units.len()),
                    Children::Elements { .. } => self.json_usage.release_bytes(2 * units.len()),
                }
            }
        }
    }
}
