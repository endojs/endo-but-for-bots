//! RegExp built-in execution, RegExpExec dispatch, and match result Arrays.

use pigiron_regexp_case_data::Unicode16;
use pigiron_regexp_matcher::{self as matcher, Input, Matched, Meter, Mode, Program, Span};

use super::{
    invalid_code, key_units,
    native::{argument, integer_or_infinity},
    realm::PropertyKey,
    Stop, Vm, VmResult, MAX_STRING_UNITS,
};
use crate::{
    heap::{
        regexp::{RegExpData, LAST_INDEX},
        ObjectId, Value,
    },
    regexp::{compile_pattern, CompileError},
    store::StoreGroup,
};

const MAX_LENGTH: f64 = ((1_u64 << 53) - 1) as f64;

impl<G: StoreGroup> Vm<'_, G> {
    pub(in crate::vm) fn regexp_exec(
        &mut self,
        receiver: &Value,
        args: &[Value],
    ) -> VmResult<Value> {
        let id = self.regexp_brand(receiver)?.ok_or(Stop::TYPE_ERROR)?;
        let input = self.regexp_exec_input(argument(args, 0))?;
        self.builtin_regexp_exec(receiver, id, input)
    }

    pub(in crate::vm) fn regexp_test(
        &mut self,
        receiver: &Value,
        args: &[Value],
    ) -> VmResult<Value> {
        if !matches!(receiver, Value::Object(_) | Value::Native(_)) {
            return Err(Stop::TYPE_ERROR);
        }
        let input = self.regexp_exec_input(argument(args, 0))?;
        let exec = self.iterator_get(receiver, &PropertyKey::from("exec"))?;
        let result = if self.is_callable(&exec)? {
            self.call(receiver, &exec, &[Value::String(input)])?
        } else {
            let id = self.regexp_brand(receiver)?.ok_or(Stop::TYPE_ERROR)?;
            self.builtin_regexp_exec(receiver, id, input)?
        };
        match result {
            Value::Null => Ok(Value::Bool(false)),
            Value::Object(_) | Value::Native(_) => Ok(Value::Bool(true)),
            _ => Err(Stop::TYPE_ERROR),
        }
    }

    fn regexp_exec_input(&mut self, argument: &Value) -> VmResult<Vec<u16>> {
        let input = self.regexp_to_string_value(argument)?;
        if input.len() > MAX_STRING_UNITS {
            return Err(Stop::Resource("string-code-units"));
        }
        Ok(input)
    }

    fn builtin_regexp_exec(
        &mut self,
        receiver: &Value,
        id: ObjectId,
        input: Vec<u16>,
    ) -> VmResult<Value> {
        let last_index = PropertyKey::String(LAST_INDEX.to_vec());
        let last = self.iterator_get(receiver, &last_index)?;
        let start = integer_or_infinity(self.number(&last)?).clamp(0.0, MAX_LENGTH) as u64;

        let RegExpData { source, flags } = {
            let fuel = &mut self.fuel;
            self.heap.regexp_data(id, |work| Self::debit(fuel, work))?
        };
        let sticky = flags.contains(&b'y');
        let stateful = sticky || flags.contains(&b'g');
        let mode = if flags.contains(&b'u') {
            Mode::Unicode
        } else {
            Mode::Unit
        };
        let flags_units = flags.iter().copied().map(u16::from).collect::<Vec<_>>();
        let (program, spent) = compile_pattern(&source, &flags_units, self.fuel.remaining);
        self.charge(spent)?;
        let program = program.map_err(stored_compile_stop)?;

        let mut meter = Meter::new(self.fuel.remaining, None);
        let matched = match_input(
            &input,
            mode,
            &program,
            if stateful { start } else { 0 },
            sticky,
            &mut meter,
        );
        self.charge(meter.spent())?;
        let (prepared, Some(found)) = matched.map_err(match_stop)? else {
            if stateful {
                self.regexp_set_last_index(receiver, &last_index, 0)?;
            }
            return Ok(Value::Null);
        };

        // Keep the guest probe and the matcher boundary distinct until the
        // profile decides how to project a successful interior Unicode probe.
        if found.probe != found.boundary_offset {
            return Err(Stop::UNSUPPORTED);
        }
        let span = project_span(&prepared, found.matched.span())?;
        if stateful {
            self.regexp_set_last_index(receiver, &last_index, span.end)?;
        }
        self.regexp_result(
            input,
            &prepared,
            &found.matched,
            span,
            flags.contains(&b'd'),
        )
    }

    pub(super) fn regexp_set_last_index(
        &mut self,
        receiver: &Value,
        key: &PropertyKey,
        end: u32,
    ) -> VmResult<()> {
        self.charge(1)?;
        self.set_binding_property(receiver, key, &Value::Number(f64::from(end)))
    }

    fn regexp_result(
        &mut self,
        input: Vec<u16>,
        prepared: &Input,
        matched: &Matched,
        full: Span,
        has_indices: bool,
    ) -> VmResult<Value> {
        let captures = matched.captures();
        let length = captures.len() as u32 + 1;
        let result = self.regexp_result_array(length)?;
        self.regexp_result_property(result, "index", &Value::Number(f64::from(full.start)))?;
        self.charge_units(input.len())?;
        let input = Value::String(input);
        self.regexp_result_property(result, "input", &input)?;
        let Value::String(input) = &input else {
            unreachable!("converted RegExp input")
        };
        let full_string = self.regexp_substring(input, Some(full))?;
        self.regexp_result_property(result, "0", &full_string)?;
        self.regexp_result_property(result, "groups", &Value::Undefined)?;
        for (index, captured) in captures.iter().enumerate() {
            let captured = captured
                .map(|span| project_span(prepared, span))
                .transpose()?;
            let string = self.regexp_substring(input, captured)?;
            self.regexp_result_property(result, &(index + 1).to_string(), &string)?;
        }
        if has_indices {
            let indices = self.regexp_result_array(length)?;
            self.regexp_result_index(indices, 0, Some(full))?;
            for (index, captured) in captures.iter().enumerate() {
                let captured = captured
                    .map(|span| project_span(prepared, span))
                    .transpose()?;
                self.regexp_result_index(indices, index + 1, captured)?;
            }
            self.regexp_result_property(indices, "groups", &Value::Undefined)?;
            self.regexp_result_property(result, "indices", &Value::Object(indices))?;
        }
        Ok(Value::Object(result))
    }

    fn regexp_substring(&mut self, input: &[u16], span: Option<Span>) -> VmResult<Value> {
        let Some(span) = span else {
            return Ok(Value::Undefined);
        };
        let units = input
            .get(span.start as usize..span.end as usize)
            .ok_or_else(|| invalid_code("RegExp projected a span outside its input"))?;
        self.charge_units(units.len())?;
        Ok(Value::String(units.to_vec()))
    }

    fn regexp_result_array(&mut self, length: u32) -> VmResult<ObjectId> {
        self.charge(1)?;
        Ok(self.heap.allocate_array(length)?)
    }

    fn regexp_result_index(
        &mut self,
        indices: ObjectId,
        index: usize,
        span: Option<Span>,
    ) -> VmResult<()> {
        let value = if let Some(span) = span {
            let pair = self.regexp_result_array(2)?;
            self.regexp_result_property(pair, "0", &Value::Number(f64::from(span.start)))?;
            self.regexp_result_property(pair, "1", &Value::Number(f64::from(span.end)))?;
            Value::Object(pair)
        } else {
            Value::Undefined
        };
        self.regexp_result_property(indices, &index.to_string(), &value)
    }

    fn regexp_result_property(
        &mut self,
        object: ObjectId,
        key: &str,
        value: &Value,
    ) -> VmResult<()> {
        self.charge(1)?;
        if !self
            .heap
            .define_data_property(object, &key_units(key), value, true, true, true)?
        {
            return Err(invalid_code("cannot define fresh RegExp Array property"));
        }
        Ok(())
    }
}

struct Found {
    matched: Matched,
    probe: u32,
    boundary_offset: u32,
}

fn match_input(
    units: &[u16],
    mode: Mode,
    program: &Program,
    start: u64,
    sticky: bool,
    meter: &mut Meter<'_>,
) -> Result<(Input, Option<Found>), matcher::Error> {
    let prepared = matcher::prepare(units, mode, meter)?;
    if start > units.len() as u64 {
        return Ok((prepared, None));
    }
    let mut probe = start as u32;
    let (mut cursor, mut boundary_offset) = if mode == Mode::Unit {
        (probe, probe)
    } else {
        containing_boundary(&prepared, probe)?
    };
    loop {
        if let Some(matched) = matcher::attempt(program, &prepared, cursor, &Unicode16, meter)? {
            return Ok((
                prepared,
                Some(Found {
                    matched,
                    probe,
                    boundary_offset,
                }),
            ));
        }
        if sticky || cursor == prepared.len() {
            return Ok((prepared, None));
        }
        cursor += 1;
        boundary_offset = prepared
            .unit_offset(cursor)
            .ok_or(matcher::Error::Boundary)?;
        probe = boundary_offset;
    }
}

fn containing_boundary(input: &Input, probe: u32) -> Result<(u32, u32), matcher::Error> {
    let mut low = 0;
    let mut high = input.len();
    let mut offset = 0;
    while low < high {
        let mid = low + (high - low).div_ceil(2);
        let mid_offset = input.unit_offset(mid).ok_or(matcher::Error::Boundary)?;
        if mid_offset <= probe {
            low = mid;
            offset = mid_offset;
        } else {
            high = mid - 1;
        }
    }
    Ok((low, offset))
}

fn project_span(input: &Input, span: Span) -> VmResult<Span> {
    let unit_offset = |boundary| {
        input
            .unit_offset(boundary)
            .ok_or_else(|| invalid_code("RegExp matcher returned an invalid boundary"))
    };
    Ok(Span {
        start: unit_offset(span.start)?,
        end: unit_offset(span.end)?,
    })
}

fn stored_compile_stop(error: CompileError) -> Stop {
    match error {
        CompileError::Fuel => Stop::Fuel,
        CompileError::Limit(limit) => Stop::Resource(limit),
        CompileError::Syntax | CompileError::Unsupported | CompileError::Invariant => {
            invalid_code("stored RegExp failed reconstruction")
        }
    }
}

fn match_stop(error: matcher::Error) -> Stop {
    use matcher::{Error, Resource};
    match error {
        Error::Resource(Resource::Fuel) => Stop::Fuel,
        Error::Resource(Resource::Input) => Stop::Resource("regexp-input"),
        Error::Resource(Resource::Program) => Stop::Resource("regexp-program"),
        Error::Resource(Resource::Scratch) => Stop::Resource("regexp-scratch"),
        Error::Resource(Resource::Allocation) => Stop::Resource("regexp-allocation"),
        Error::InvalidProgram | Error::Boundary | Error::Deferred(_) => {
            invalid_code("RegExp matcher failed")
        }
    }
}

#[cfg(test)]
mod tests;
