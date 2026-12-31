//! Host-facing value and uncaught-exception rendering.
use super::*;

/// The most bytes one host render emits before [`RENDER_TRUNCATED`].
///
/// The render is unmetered, but its width is the guest's choice: a holey
/// array's `length` or a wide array of references to one long string costs a
/// handful of computrons and would otherwise render to an unbounded host
/// `String`, one allocation that can abort the host. Every legitimate
/// completion in the pinned corpora is a few kilobytes at most, far under this.
pub(super) const MAX_RENDER_BYTES: usize = 64 << 20;

/// Appended once, in place of the rest, to a render cut at
/// [`MAX_RENDER_BYTES`].
pub(super) const RENDER_TRUNCATED: &str = "...<render truncated>";

/// Append `text` to `out` unless that takes `out` past [`MAX_RENDER_BYTES`];
/// then append the prefix that fits, cut at a character boundary, and the
/// marker, and return `false`: the render is complete. A nested render that
/// was itself cut is cut again at the same byte, so the marker is never
/// doubled.
fn push_capped(out: &mut String, text: &str) -> bool {
    if out.len() + text.len() <= MAX_RENDER_BYTES {
        out.push_str(text);
        return true;
    }
    let mut end = MAX_RENDER_BYTES.saturating_sub(out.len()).min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    out.push_str(&text[..end]);
    out.push_str(RENDER_TRUNCATED);
    false
}

impl Interp {
    /// Render a host diagnostic without guest calls or guest heap writes.
    /// Primitive values and supported built-in data use their ordinary display
    /// form. This is not observable ECMAScript ToString: getters, proxies and
    /// custom coercion hooks never execute here. Nested arrays and wrappers
    /// share the native-depth ceiling; a refused completion is reported through
    /// the host-render channel, while a thrown value uses a reference stub.
    pub(super) fn render(&self, s: &Slot) -> Result<String, Step> {
        self.render_at(s, self.native_depth)
    }

    /// The renderer's budget for one more level of element recursion, or the
    /// refusal. Charged only where the renderer actually descends, so a
    /// scalar or an error object renders at any depth — including a
    /// diagnostic render at the very ceiling — and only nesting is refused.
    pub(super) fn render_descend(&self, depth: usize) -> Result<usize, Step> {
        if depth + LIGHT_FRAME_COST > NATIVE_DEPTH_LIMIT {
            return Err(Step::Host(Halt::ReentryLimit {
                depth: depth + LIGHT_FRAME_COST,
                limit: NATIVE_DEPTH_LIMIT,
            }));
        }
        Ok(depth + LIGHT_FRAME_COST)
    }

    pub(super) fn render_at(&self, s: &Slot, depth: usize) -> Result<String, Step> {
        let mut out = String::new();
        self.render_into(s, depth, &mut out)?;
        Ok(out)
    }

    /// Append the render of `s` to `out`. An array renders its elements
    /// joined with commas, each in turn; the nesting is an explicit stack of
    /// open arrays (STACK-DEPTH-REFACTOR.md B8), each charged
    /// [`Self::render_descend`] before its first element as the recursion
    /// was, so the same render is refused at the same depth on a flat host
    /// stack. The output stops at [`MAX_RENDER_BYTES`] (see
    /// [`push_capped`]); nothing is charged for the render either way.
    fn render_into(&self, s: &Slot, depth: usize, out: &mut String) -> Result<(), Step> {
        // (array, next index, the depth its elements render at)
        let mut open: Vec<(crate::value::SlotIndex, u32, usize)> = Vec::new();
        let mut next = Some((*s, depth));
        loop {
            if let Some((value, depth)) = next.take() {
                match value.value {
                    // An `arguments` object is stored in the array side table
                    // for its indexed elements but renders as its tag, below.
                    Payload::Reference(r)
                        if !self.arguments_objects.contains(&r) && self.arrays.contains_key(&r) =>
                    {
                        // An array stringifies through `Array.prototype.toString`
                        // → `join(",")`: each index in `[0, length)` rendered,
                        // holes and `undefined`/`null` rendered as the empty
                        // string, joined with commas.
                        open.push((r, 0, self.render_descend(depth)?));
                    }
                    _ => {
                        if !push_capped(out, &self.render_leaf(&value, depth)?) {
                            return Ok(());
                        }
                    }
                }
            }
            let Some(top) = open.last_mut() else {
                return Ok(());
            };
            let (r, i, depth) = *top;
            let a = &self.arrays[&r];
            if i >= a.length {
                open.pop();
                continue;
            }
            top.1 += 1;
            if i > 0 && !push_capped(out, ",") {
                return Ok(());
            }
            if let Some(item) = a.items().get(&i) {
                if item.kind != Kind::Undefined && item.kind != Kind::Null {
                    next = Some((*item, depth));
                }
            } else if let Some(id) = self.symbol_ids.get(i.to_string()).copied() {
                // A restrictive `defineProperty` descriptor moves the index
                // out of the compact item table and into the ordinary
                // property chain. Include a materialized data index in the
                // diagnostic as the guest `join` path's MOP read does. (An
                // accessor would require re-entering guest code after the run
                // and remains outside this read-only renderer.)
                if let Some(property) = self.find_property(r, id) {
                    let item = self.slots.get(property);
                    if item.flag & (XS_GETTER_FLAG | XS_SETTER_FLAG) == 0
                        && item.kind != Kind::Undefined
                        && item.kind != Kind::Null
                    {
                        next = Some((item, depth));
                    }
                }
            }
        }
    }

    /// The render of a value that is not an array (see
    /// [`Self::render_into`]).
    fn render_leaf(&self, s: &Slot, depth: usize) -> Result<String, Step> {
        Ok(match s.value {
            Payload::String(_) | Payload::Rope(_) => {
                String::from_utf16_lossy(&self.diagnostic_units(*s))
            }
            // A BigInt completion renders as its decimal magnitude (XS's
            // `String(aBigInt)`), no `n` suffix.
            Payload::BigInt(off) => {
                let (neg, mag) = self.read_bigint(off);
                bi_to_decimal(neg, &mag)
            }
            Payload::Reference(r) => {
                if self.arguments_objects.contains(&r) {
                    // An `arguments` object's `Object.prototype.toString`
                    // builtinTag is `Arguments` (its prototype is
                    // `Object.prototype`, so `String(arguments)` does NOT run
                    // `Array.prototype.join`). It is stored in the array side
                    // table for its indexed elements, so `render_into` leaves
                    // it to this arm rather than joining it, which would
                    // mis-render `1,2` where the oracle reports
                    // `[object Arguments]`.
                    "[object Arguments]".to_string()
                } else if self.typed_arrays.contains_key(&r) {
                    // A TypedArray's `toString` IS `Array.prototype.toString`
                    // (`%TypedArray%.prototype.toString === Array.prototype.
                    // toString`), so `String(new Int8Array(3))` is the `join(",")`
                    // of its elements (`0,0,0`) — NOT the `[object …]` tag its
                    // shared `Symbol.toStringTag` would give through
                    // `Object.prototype.toString`. Render each in-bounds element.
                    let ta = self.typed_arrays[&r];
                    let mut out = String::new();
                    for i in 0..self.ta_length_or_zero(ta) {
                        // Past the cap the caller cuts this text anyway.
                        if out.len() > MAX_RENDER_BYTES {
                            break;
                        }
                        if i > 0 {
                            out.push(',');
                        }
                        // A BigInt-element view (kinds 0/1) reads through the
                        // decimal helper; every other kind decodes to a Number.
                        let text = if ta.kind <= 1 {
                            self.typed_array_element_bigint_decimal(ta, i)
                        } else {
                            match self.typed_array_element_get(ta, i) {
                                Some(slot) => self.render_at(&slot, depth)?,
                                None => String::new(),
                            }
                        };
                        out.push_str(&text);
                    }
                    out
                } else if self.array_buffers.contains_key(&r) {
                    // `ArrayBuffer`/`SharedArrayBuffer` inherit
                    // `Object.prototype.toString`; their prototype's
                    // `Symbol.toStringTag` is `ArrayBuffer`/`SharedArrayBuffer`.
                    if self.shared_buffers.contains(&r) {
                        "[object SharedArrayBuffer]".to_string()
                    } else {
                        "[object ArrayBuffer]".to_string()
                    }
                } else if self.data_views.contains_key(&r) {
                    // `DataView` inherits `Object.prototype.toString`; its
                    // prototype's `Symbol.toStringTag` is `DataView`.
                    "[object DataView]".to_string()
                } else if let Some(c) = self.collections.get(&r) {
                    // A Map/Set/WeakMap/WeakSet stringifies through
                    // `Object.prototype.toString` under its `Symbol.toStringTag`
                    // ("Map"/"Set"/…): `[object Map]` &co. — the completion the
                    // oracle reports for a bare collection.
                    match c.kind {
                        CollKind::Map => "[object Map]".to_string(),
                        CollKind::Set => "[object Set]".to_string(),
                        CollKind::WeakMap => "[object WeakMap]".to_string(),
                        CollKind::WeakSet => "[object WeakSet]".to_string(),
                    }
                } else if self.promises.contains_key(&r) {
                    // A promise stringifies through `Object.prototype.toString`
                    // under its `Symbol.toStringTag` ("Promise"): `[object
                    // Promise]` — the completion the oracle reports for a bare
                    // promise.
                    "[object Promise]".to_string()
                } else if let Some(d) = self.regexps.get(&r) {
                    // A RegExp stringifies through `RegExp.prototype.toString`
                    // as the `/source/flags` literal (the empty pattern renders
                    // its `(?:)` source).
                    let (source, _alloc) = self.regexp_source_units(r);
                    format!("/{}/{}", String::from_utf16_lossy(&source), d.flags)
                } else if self.error_data.contains_key(&r) {
                    let name = self.render_error_property(r, "name", "Error");
                    let message = self.render_error_property(r, "message", "");
                    if name.is_empty() {
                        message
                    } else if message.is_empty() {
                        name
                    } else {
                        format!("{name}: {message}")
                    }
                } else if let Some(prim) = self.wrapper_data.get(&r).copied() {
                    // A primitive wrapper (`new Boolean`/`Number`/`String`)
                    // stringifies as its wrapped primitive value.
                    self.render_at(&prim, self.render_descend(depth)?)?
                } else if let Some(n) = self.native_of(r) {
                    // A native (intrinsic) function stringifies through
                    // `Function.prototype.toString` as a host function
                    // (verified against the pin for a bare `Object`/`Boolean`).
                    format!("function [\"{}\"] (){{[native code]}}", n.display_name())
                } else if let Some(fi) = self
                    .functions
                    .get(&r)
                    .filter(|fi| fi.native.is_none() && fi.method.is_none())
                {
                    // A user (bytecode) function, an arrow, a class constructor,
                    // or a bound function (`f.bind(...)`, whose `name` is already
                    // `"bound "+target`) stringifies through the SAME
                    // `Function.prototype.toString` host-function synthesis the
                    // pinned Moddable emits for every callable:
                    // `function ["<name>"] (){[native code]}`, its own `.name`
                    // interpolated (empty for an anonymous function/arrow). XS's
                    // toString never reproduces the source text, so no
                    // source-span retention is needed; this is a display-only
                    // render (no metering), closing the `non-primitive-
                    // completion` gap for a function-valued completion. A native
                    // *prototype method* (`[].map`, dispatched by `NativeMethod`
                    // so `native_of` is `None`) is excluded here: its `FuncInfo`
                    // carries no `.name`, so it stays the generic reference stub
                    // rather than mis-render as an empty-named host function
                    // (which would turn an honest skip into a divergence).
                    format!("function [\"{}\"] (){{[native code]}}", fi.name)
                } else if let Some(tag) = self.string_tag_of(r) {
                    // An ordinary object carrying a string `Symbol.toStringTag`
                    // on its own/inherited chain stringifies through
                    // `Object.prototype.toString` step 15 as `[object <Tag>]`.
                    // In the pinned oracle profile no *metered* case has such a
                    // tag (only guest-set tags reach here), so this closes the
                    // gap for a `Symbol.toStringTag` completion without
                    // perturbing a covered case (which has no tag and falls
                    // through to the generic reference stub below).
                    format!("[object {}]", tag)
                } else {
                    slot_to_ecma_string(s)
                }
            }
            _ => slot_to_ecma_string(s),
        })
    }

    /// Read a live error field without invoking accessors, proxies or object
    /// coercion. Explicit placeholders distinguish unavailable data from an
    /// absent property. Construction-time ErrorInfo remains snapshot metadata,
    /// not the authority for the error's current display text.
    fn render_error_property(
        &self,
        mut object: crate::value::SlotIndex,
        name: &str,
        default: &str,
    ) -> String {
        let Some(&id) = self.symbol_ids.get(name) else {
            return default.to_string();
        };
        // Even a corrupt prototype chain cannot make a host diagnostic loop.
        for _ in 0..self.slots.capacity() {
            if object.is_null() {
                return default.to_string();
            }
            if self.proxies.contains_key(&object) {
                return "<proxy>".to_string();
            }
            if let Some(property) = self.find_property(object, id) {
                let value = self.slots.get(property);
                if value.flag & (XS_GETTER_FLAG | XS_SETTER_FLAG) != 0 {
                    return "<accessor>".to_string();
                }
                return match value.kind {
                    Kind::Undefined => default.to_string(),
                    Kind::Reference => "<object>".to_string(),
                    Kind::Symbol => self.render_symbol_lossy(value),
                    _ => self.render_or_stub(&value),
                };
            }
            object = self.instance_prototype(object);
        }
        "<prototype cycle>".to_string()
    }

    /// ECMAScript `ToString` of an escaping thrown value, run IN the guest.
    ///
    /// This is the symmetric twin of the oracle shim's
    /// `endor_error_from_exception` (`xs-oracle/csrc/xs_shim.c:126`), which
    /// runs `fxToString` on `mxException` inside a `mxTry`/`mxCatch` and falls
    /// back to the literal `(exception stringification threw)` when the
    /// stringification itself throws. XS reports what a guest `toString`
    /// returns, so a `Test262Error` whose prototype `toString` yields
    /// `"Test262Error: " + this.message` (`harness/sta.js:18`) is reported by
    /// that name. Nothing readable without running guest code can produce that
    /// string, which is why [`Self::render_uncaught`]'s guest-free
    /// approximation cannot match it and must not try.
    ///
    /// **The cost is not charged.** The shim reads `out->computrons`,
    /// `meter_raw`, `heap_count` and `chunks_size` from the machine BEFORE it
    /// stringifies (`xs_shim.c:507-510`; 512 is the stringify call
    /// those reads are contrasted with), so XS's reported meter excludes the
    /// diagnostic render. Snapshotting the meter and the dispatch count across
    /// it is therefore what makes the two engines comparable, not a
    /// convenience: charging it here would make every throwing case's
    /// computrons disagree with an oracle that does not charge it.
    ///
    /// Callable only where a live `code` buffer exists, because `ToPrimitive`
    /// threads it into `call_primitive_method` to resume the dispatch loop.
    /// That is the throw's own exit in `run_inner`, which still holds both.
    fn render_thrown_with_guest(&mut self, code: &[u8], value: Slot) -> Result<String, Step> {
        let meter = self.meter.state();
        let dispatched = self.n_dispatched;
        // Bound the window. The default boundary spends ZERO guest
        // instructions, so opting in must not hand a thrown value unbounded
        // execution: `throw {toString(){ while(true){} }}` otherwise never
        // returns, and the in-repo harness suites run with `case_timeout` 0.
        // A finite `step_limit` bounds dispatches, built-in work and, via the
        // bounded-mode wedge guard (`dispatch.rs:193`), live slots at
        // `BOUNDED_RUN_SLOT_CEILING` — so an allocating render trips
        // `Halt::StepLimit` instead of panicking through `heap_exhausted()`
        // and rewriting the run's verdict to `HeapExhausted`. Either way the
        // halt propagates below rather than becoming a string.
        let step_limit = self.step_limit;
        let native = self.bounded_native_raw;
        self.step_limit = dispatched.saturating_add(RENDER_DISPATCH_BUDGET);
        self.bounded_native_raw = 0;
        let rendered = self.to_string_units(code, value);
        self.step_limit = step_limit;
        self.bounded_native_raw = native;
        self.meter.restore(meter);
        self.n_dispatched = dispatched;
        match rendered {
            Ok(units) => Ok(SymbolName::from_units(&units).to_string()),
            // A GUEST throw inside `toString` is the shim's own sentinel case:
            // `endor_error_from_exception` catches it and reports this literal.
            // An `Object.create(null)` with no `toString` reaches it in both
            // engines.
            Err(Step::Threw { .. }) => Ok("(exception stringification threw)".to_string()),
            // Anything else is the ENGINE saying it cannot continue --
            // `NotImplemented`, `Refused`, `StepLimit`, `EngineInvariant`, an
            // escaped control transfer. Collapsing those into the sentinel
            // above would make a port coverage gap indistinguishable from a
            // guest throw and record it as AGREEMENT with the oracle, which is
            // the laundering this whole change exists to undo, one layer down.
            // `finish_step` turns it into the honest halt instead, and the 262
            // harness names it (`declined_verdict`, `xst.rs:891`).
            Err(fault) => Err(fault),
        }
    }

    /// [`Self::render_thrown_with_guest`] for the one throw that escapes a
    /// run, leaving every other `Step` to the guest-free boundary.
    pub(super) fn finish_step_rendering_throws(
        &mut self,
        code: &[u8],
        step: Step,
        enabled: bool,
    ) -> Halt {
        // RELABEL, never construct. `throw_construction_sites.rs` locks
        // `Halt::Throw` to the two places that may create one, and this is not
        // a third: `finish_step` still builds the halt, off the same unwound
        // jump chain, and only its diagnostic text is replaced afterwards.
        if let (true, Step::Threw { value, .. }) = (enabled, &step) {
            let value = *value;
            match self.render_thrown_with_guest(code, value) {
                Ok(text) => {
                    let mut halt = self.finish_step(step);
                    if let Halt::Throw { rendered, .. } = &mut halt {
                        *rendered = text;
                    }
                    return halt;
                }
                // The render faulted. Report the fault, not the throw: the
                // guest's own verdict is no longer the whole story, and a
                // silently sentinel-ised gap is worse than a named halt.
                Err(fault) => return self.finish_step(fault),
            }
        }
        self.finish_step(step)
    }

    /// Once a throw reaches the host, rendering must not resume the guest or
    /// change its decided outcome. In particular it cannot allocate guest
    /// objects, enqueue jobs, call a meter host, or swallow a second halt.
    pub(super) fn render_uncaught(&self, v: Slot) -> String {
        let rendered = self.render_or_stub(&v);
        // A thrown plain object renders through `Object.prototype.toString` as
        // `[object Object]`, which tells the host nothing — and `eshost`'s
        // `parseError` regex wants `Name: message`. A guest that throws a
        // non-`Error` carrying a string `message` is the common shape (test262's
        // `Test262Error` is exactly it: `sta.js` sets `this.message` and puts
        // `toString` on the prototype), so report that pair when it is there.
        //
        // Read, never call: the prototype `toString` that would produce this
        // string properly is guest code, and this boundary must not resume the
        // guest. `render_error_property` walks the prototype chain
        // for data properties only, which is the same thing the `Error` branch
        // of `render` already does for a live `name`/`message`.
        if let Some(tag) = rendered
            .strip_prefix("[object ")
            .and_then(|rest| rest.strip_suffix(']'))
        {
            if let Payload::Reference(r) = v.value {
                let message = self.render_error_property(r, "message", "");
                // The placeholders (`<accessor>`, `<proxy>`, `<object>`) mean
                // the text is not readable without running guest code.
                if !message.is_empty() && !message.starts_with('<') {
                    // The tag, not the constructor's `name`: it is what
                    // `Object.prototype.toString` reports for this value and
                    // needs no further reads, where a constructor's `name` is
                    // not reliably a plain slot this may read. The pair claims
                    // no more than the `[object …]` it replaces.
                    return format!("{tag}: {message}");
                }
            }
        }
        rendered
    }

    /// [`Self::render`], or the bounded reference stub when the render
    /// refuses the value (a self-containing or very deep array runs past the
    /// native-recursion budget) — for the throw-site and host-boundary
    /// renders of a thrown value, which must not turn the throw into a halt.
    pub(super) fn render_or_stub(&self, s: &Slot) -> String {
        self.render(s).unwrap_or_else(|_| slot_to_ecma_string(s))
    }

    /// The string value of an instance's `Symbol.toStringTag` (own or
    /// inherited), for the completion-render boundary — a read-only (`&self`)
    /// analogue of [`Self::string_to_string_tag`] that never interns. Returns
    /// `None` when the well-known `Symbol.toStringTag` was never used as a key
    /// (so no property can carry it), when no chain slot holds it, or when the
    /// held value is not a string (`Object.prototype.toString` ignores a
    /// non-string tag).
    pub(super) fn string_tag_of(&self, inst: crate::value::SlotIndex) -> Option<String> {
        // The well-known `Symbol.toStringTag`'s descriptor identity, then the
        // interned key id it maps to. Both must already exist: a program that
        // set `[Symbol.toStringTag]` interned the key when it wrote the
        // property, so a missing entry means no such property can exist.
        let descriptor = self
            .well_known_symbols
            .iter()
            .find_map(|(name, value)| (*name == "toStringTag").then_some(value.value))?;
        let descriptor = match descriptor {
            Payload::Reference(d) => d,
            _ => return None,
        };
        let tag_id = *self.symbol_key_ids.get(&descriptor)?;
        let mut cur = inst;
        while !cur.is_null() {
            if let Some(prop) = self.find_property(cur, tag_id) {
                let slot = self.slots.get(prop);
                if slot.kind == Kind::String {
                    return Some(String::from_utf16_lossy(&self.diagnostic_units(slot)));
                }
                return None;
            }
            cur = self.instance_prototype(cur);
        }
        None
    }

    /// The descriptive string of a symbol value (XS's `fxSymbolToString`):
    /// `Symbol(` + the description (empty when the description is `undefined`)
    /// + `)`. A symbol carries `Payload::Reference(desc)`, the description slot
    /// (a `String` or `undefined`).
    pub(super) fn render_symbol_lossy(&self, sym: Slot) -> String {
        String::from_utf16_lossy(&self.symbol_descriptive_units(sym))
    }

    pub(super) fn symbol_descriptive_units(&self, sym: Slot) -> Vec<u16> {
        let mut out: Vec<u16> = "Symbol(".encode_utf16().collect();
        if let Payload::Reference(d) = sym.value {
            if let Payload::String(off) = self.slots.get(d).value {
                out.extend(self.str_units(off));
            }
        }
        out.push(u16::from(b')'));
        out
    }
}
