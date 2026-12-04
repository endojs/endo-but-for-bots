//! RegExp built-in execution, RegExpExec dispatch, and match result Arrays.

use pigiron_regexp_case_data::Unicode16;
use pigiron_regexp_matcher::{self as matcher, Mode, Span};
use pigiron_regexp_matcher_lookahead_v2 as lookahead_matcher;
use pigiron_regexp_matcher_modifiers_v4 as scoped_matcher;
use pigiron_regexp_matcher_properties_v3 as property_matcher;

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
    regexp::{compile_pattern, CompileError, Program},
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
        let (program, spent) =
            compile_pattern(self.profile, &source, &flags_units, self.fuel.remaining);
        self.charge(spent)?;
        let program = program.map_err(stored_compile_stop)?;

        let (matched, spent) = execute_matcher(
            &input,
            mode,
            &program,
            if stateful { start } else { 0 },
            sticky,
            self.fuel.remaining,
        );
        self.charge(spent)?;
        let Some(found) = matched? else {
            if stateful {
                self.regexp_set_last_index(receiver, &last_index, 0)?;
            }
            return Ok(Value::Null);
        };
        if stateful {
            self.regexp_set_last_index(receiver, &last_index, found.full.end)?;
        }
        self.regexp_result(
            input,
            found.full,
            &found.captures[..found.capture_count],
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
        full: Span,
        captures: &[Option<Span>],
        has_indices: bool,
    ) -> VmResult<Value> {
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
            let string = self.regexp_substring(input, *captured)?;
            self.regexp_result_property(result, &(index + 1).to_string(), &string)?;
        }
        if has_indices {
            let indices = self.regexp_result_array(length)?;
            self.regexp_result_index(indices, 0, Some(full))?;
            for (index, captured) in captures.iter().enumerate() {
                self.regexp_result_index(indices, index + 1, *captured)?;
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

struct ProjectedMatch {
    full: Span,
    captures: [Option<Span>; 64],
    capture_count: usize,
}

fn execute_matcher(
    units: &[u16],
    mode: Mode,
    program: &Program,
    start: u64,
    sticky: bool,
    fuel: u64,
) -> (VmResult<Option<ProjectedMatch>>, u64) {
    macro_rules! execute {
        ($leaf:ident, $program:expr) => {{
            let mut meter = $leaf::Meter::new(fuel, None);
            let result = (|| {
                let prepared = $leaf::prepare(units, mode, &mut meter).map_err(match_stop)?;
                if start > units.len() as u64 {
                    return Ok(None);
                }
                let offset = |boundary| prepared.unit_offset(boundary);
                let found = match_input(
                    mode,
                    start as u32,
                    sticky,
                    prepared.len(),
                    offset,
                    |cursor| $leaf::attempt($program, &prepared, cursor, &Unicode16, &mut meter),
                )?;
                let Some(matched) = found else {
                    return Ok(None);
                };
                let full = project_span(offset, units.len(), matched.span())?;
                let mut projected = ProjectedMatch {
                    full,
                    captures: [None; 64],
                    capture_count: matched.captures().len(),
                };
                let captures = projected
                    .captures
                    .get_mut(..projected.capture_count)
                    .ok_or_else(|| invalid_code("RegExp matcher returned too many captures"))?;
                for (destination, span) in captures.iter_mut().zip(matched.captures()) {
                    *destination = span
                        .map(|span| project_span(offset, units.len(), span))
                        .transpose()?;
                }
                Ok(Some(projected))
            })();
            (result, meter.spent())
        }};
    }
    match program {
        Program::Core(program) => execute!(matcher, program),
        Program::Lookahead(program) => execute!(lookahead_matcher, program),
        Program::Properties(program) => execute!(property_matcher, program),
        // req: REGUESTSCOPE-EXEC-1, REGUESTSCOPE-WORK-1
        Program::Scoped(program) => execute!(scoped_matcher, program),
    }
}

fn match_input<T>(
    mode: Mode,
    mut probe: u32,
    sticky: bool,
    len: u32,
    offset: impl Fn(u32) -> Option<u32>,
    mut attempt: impl FnMut(u32) -> Result<Option<T>, matcher::Error>,
) -> VmResult<Option<T>> {
    let invalid_boundary = || match_stop(matcher::Error::Boundary);
    let (mut cursor, mut boundary_offset) = if mode == Mode::Unit {
        (probe, probe)
    } else {
        let cursor = containing_boundary(len, probe, &offset).ok_or_else(invalid_boundary)?;
        (cursor, offset(cursor).ok_or_else(invalid_boundary)?)
    };
    loop {
        if let Some(matched) = attempt(cursor).map_err(match_stop)? {
            // A successful start inside a surrogate pair is outside the
            // development profiles. Failure still follows ordinary search.
            if probe != boundary_offset {
                return Err(Stop::UNSUPPORTED);
            }
            return Ok(Some(matched));
        }
        if sticky || cursor == len {
            return Ok(None);
        }
        cursor += 1;
        boundary_offset = offset(cursor).ok_or_else(invalid_boundary)?;
        probe = boundary_offset;
    }
}

fn containing_boundary(len: u32, probe: u32, offset: impl Fn(u32) -> Option<u32>) -> Option<u32> {
    let mut low = 0;
    let mut high = len;
    while low < high {
        let mid = low + (high - low).div_ceil(2);
        if offset(mid)? <= probe {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    Some(low)
}

fn project_span(offset: impl Fn(u32) -> Option<u32>, len: usize, span: Span) -> VmResult<Span> {
    let invalid_span = || invalid_code("RegExp matcher returned an invalid span");
    let start = offset(span.start).ok_or_else(invalid_span)?;
    let end = offset(span.end).ok_or_else(invalid_span)?;
    if end < start || end as usize > len {
        return Err(invalid_span());
    }
    Ok(Span { start, end })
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
