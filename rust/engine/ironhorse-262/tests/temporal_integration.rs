//! XS-differential regressions for the js-25 "Temporal integration" surface:
//! `Temporal.Duration.compare`/`total`/`round` with a `relativeTo` reference,
//! and `Temporal.ZonedDateTime.prototype.until`/`since` with a calendar
//! `largestUnit`, time differences for Instant and PlainTime, and calendar
//! differences for PlainDate and PlainYearMonth.
//!
//! The pinned Moddable XS oracle has no `Temporal` global, so — exactly as in
//! `temporal_zoned.rs` — every case runs to an `Agreement::IronhorseOnlyComplete`
//! against a `ReferenceError: get Temporal: undefined variable` oracle abort.
//! Because the oracle cannot compare a Temporal result, these tests are the only
//! correctness gate for the calendar-relative arithmetic: each pins Ironhorse's
//! own rendered result to an exact, spec-derived expected value (drawn from the
//! matching official test262 case's own assertions where possible).

use ironhorse_262::{dual_run, Agreement};

fn temporal_result(source: &str, expected: &str) {
    let run = dual_run(source).expect("the XS oracle machine must start");
    assert_eq!(
        run.agreement,
        Agreement::IronhorseOnlyComplete,
        "{source}: {run:?}"
    );
    assert_eq!(
        run.oracle_error,
        "ReferenceError: get Temporal: undefined variable"
    );
    assert_eq!(run.ironhorse_result, expected, "{source}: {run:?}");
}

/// Pin only Ironhorse's rendered result, not the oracle agreement — the correct
/// shape for a `try`/`catch` source, where the oracle *also* completes (it
/// catches its own missing-`Temporal` `ReferenceError`). Mirrors the catchable-
/// error idiom in `temporal_core.rs`/`temporal_plain.rs`.
fn temporal_ironhorse(source: &str, expected: &str) {
    let run = dual_run(source).expect("the XS oracle machine must start");
    assert_eq!(run.ironhorse_result, expected, "{source}: {run:?}");
}

/// Assert that `expr` throws a `RangeError` under Ironhorse.
fn temporal_range_error(expr: &str) {
    temporal_ironhorse(
        &format!("var e=false;try{{{expr}}}catch(x){{e=x instanceof RangeError}}e"),
        "true",
    );
}

#[test]
fn instant_difference_defaults_to_seconds_and_balances_after_rounding() {
    temporal_result(
        "new Temporal.Instant(0n).until(new Temporal.Instant(3661000000001n)).toString()",
        "PT3661.000000001S",
    );
    temporal_result(
        "new Temporal.Instant(0n).until(new Temporal.Instant(3599999999999n), \
         {largestUnit:'hours', smallestUnit:'second', roundingMode:'ceil'}).toString()",
        "PT1H",
    );
    temporal_result(
        "new Temporal.Instant(0n).since(new Temporal.Instant(90000000000n), \
         {smallestUnit:'minutes', roundingMode:'ceil'}).toString()",
        "-PT1M",
    );
}

#[test]
fn plain_time_difference_rounds_the_signed_span_without_wrapping() {
    temporal_result(
        "new Temporal.PlainTime(0).until(new Temporal.PlainTime(23,45), \
         {smallestUnit:'hour', roundingMode:'halfExpand'}).toString()",
        "PT24H",
    );
    temporal_result(
        "new Temporal.PlainTime(1).since(new Temporal.PlainTime(3,5), \
         {largestUnit:'minutes', smallestUnit:'minute', roundingIncrement:10.5, \
          roundingMode:'halfEven'}).minutes",
        "-120",
    );
}

#[test]
fn time_difference_reads_options_in_order_even_for_equal_inputs() {
    temporal_result(
        "var log = ''; var t = new Temporal.Instant(0n);
         try { t.until(t, {
             get smallestUnit() { log += 's'; return 'second' },
             get roundingMode() { log += 'm'; return 'trunc' },
             get roundingIncrement() { log += 'i'; return 1 },
             get largestUnit() { log += 'l'; return 'day' },
         }) } catch (e) { log += e.name }
         log",
        "limsRangeError",
    );
}

#[test]
fn time_difference_rejects_invalid_options() {
    for options in [
        "{smallestUnit:'hour', largestUnit:'minute'}",
        "{smallestUnit:'second', roundingIncrement:7}",
        "{roundingIncrement:0.9}",
        "{roundingMode:'halfUp'}",
        "{largestUnit:'hourss'}",
    ] {
        temporal_range_error(&format!(
            "new Temporal.PlainTime().since(new Temporal.PlainTime(), {options})"
        ));
    }
    temporal_ironhorse(
        "var e; try { new Temporal.Instant(0n).until(new Temporal.Instant(1n), 'second') }
         catch (x) { e = x.name } e",
        "TypeError",
    );
}

#[test]
fn duration_compare_time_units_needs_no_relative_to() {
    // built-ins/Temporal/Duration/compare/basic.js (time-only prefix).
    temporal_result("Temporal.Duration.compare(new Temporal.Duration(0,0,0,0,5,5,5,5,5,5), new Temporal.Duration(0,0,0,0,5,5,5,5,5,5))", "0");
    temporal_result("Temporal.Duration.compare(new Temporal.Duration(0,0,0,0,5,4,5,5,5,5), new Temporal.Duration(0,0,0,0,5,5,5,5,5,5))", "-1");
    temporal_result("Temporal.Duration.compare(new Temporal.Duration(0,0,0,0,5,5,5,5,5,5), new Temporal.Duration(0,0,0,0,5,4,5,5,5,5))", "1");
    // Days without a relativeTo are exact 24-hour days.
    temporal_result("Temporal.Duration.compare(new Temporal.Duration(0,0,0,2), new Temporal.Duration(0,0,0,0,48))", "0");
}

#[test]
fn duration_compare_calendar_units_require_relative_to() {
    // Calendar units with no relativeTo is a RangeError (compare/basic.js).
    temporal_range_error(
        "Temporal.Duration.compare(new Temporal.Duration(5), new Temporal.Duration(4))",
    );
    temporal_range_error("new Temporal.Duration(0,5).total({unit:'day'})");
    temporal_range_error("new Temporal.Duration(0,5).total({unit:'year'})");
}

#[test]
fn duration_compare_with_relative_to() {
    // built-ins/Temporal/Duration/compare/relativeto-year.js
    temporal_result("Temporal.Duration.compare(new Temporal.Duration(1), new Temporal.Duration(0,0,0,365), { relativeTo: Temporal.PlainDate.from('2017-01-01') })", "0");
    temporal_result("Temporal.Duration.compare(new Temporal.Duration(1), new Temporal.Duration(0,0,0,365), { relativeTo: Temporal.PlainDate.from('2016-01-01') })", "1");
    // A ZonedDateTime relativeTo reduces to its local date (fixed offset).
    temporal_result("Temporal.Duration.compare(new Temporal.Duration(0,1), new Temporal.Duration(0,0,0,31), { relativeTo: new Temporal.ZonedDateTime(0n, 'UTC') })", "0");
    // A property-bag relativeTo (2016-02 has 29 days).
    temporal_result("Temporal.Duration.compare(new Temporal.Duration(0,1), new Temporal.Duration(0,0,0,29), { relativeTo: { year: 2016, month: 2, day: 1 } })", "0");
    // A relativeTo string.
    temporal_result("Temporal.Duration.compare(new Temporal.Duration(0,0,1), new Temporal.Duration(0,0,0,7), { relativeTo: '2020-01-01' })", "0");
}

#[test]
fn duration_total_balances_calendar_units() {
    // built-ins/Temporal/Duration/prototype/total/balances-days-up-to-both-years-and-months.js
    temporal_result("new Temporal.Duration(0, 11, 0, 396).total({ unit: 'years', relativeTo: new Temporal.PlainDate(2017, 1, 1) })", "2");
    temporal_result("new Temporal.Duration(0, -11, 0, -396).total({ unit: 'years', relativeTo: new Temporal.PlainDate(2017, 1, 1) })", "-2");
    // Whole months across a year boundary.
    temporal_result("new Temporal.Duration(1, 1).total({ unit: 'months', relativeTo: new Temporal.PlainDate(2020, 1, 1) })", "13");
}

#[test]
fn duration_total_fixed_units() {
    // A day is 24 hours; a week is 7 days.
    temporal_result("new Temporal.Duration(0,0,0,1).total({ unit: 'hours', relativeTo: new Temporal.PlainDate(2020, 1, 1) })", "24");
    temporal_result("new Temporal.Duration(0,0,0,14).total({ unit: 'weeks', relativeTo: new Temporal.PlainDate(2020, 1, 1) })", "2");
    // The bare-string unit form needs no relativeTo for time-only durations.
    temporal_result("new Temporal.Duration(0,0,0,0,90).total('minutes')", "5400");
    temporal_result("new Temporal.Duration(0,0,0,0,1,30).total('minutes')", "90");
}

#[test]
fn duration_round_relative_time_units() {
    // Half-expand rounding of a sub-day duration against a relativeTo.
    temporal_result("new Temporal.Duration(0,0,0,0,1,30).round({ smallestUnit: 'hour', relativeTo: new Temporal.PlainDate(2020, 1, 1) }).toString()", "PT2H");
    temporal_result("new Temporal.Duration(0,0,0,0,1,29).round({ smallestUnit: 'hour', relativeTo: new Temporal.PlainDate(2020, 1, 1) }).toString()", "PT1H");
    // Day-granularity rounding, balanced to a day largestUnit.
    temporal_result("new Temporal.Duration(0,0,0,1,12).round({ smallestUnit: 'day', relativeTo: new Temporal.PlainDate(2020, 1, 1) }).toString()", "P2D");
    // built-ins/Temporal/Duration/prototype/round/valid-increments.js — the
    // result is a Temporal.Duration for a calendar-carrying duration.
    temporal_result("new Temporal.Duration(5,5,5,5,5,5,5,5,5,5).round({ smallestUnit: 'hours', roundingIncrement: 12, relativeTo: new Temporal.PlainDate(2020, 1, 1) }) instanceof Temporal.Duration", "true");
}

#[test]
fn duration_round_requires_a_unit_and_relative_to() {
    // Neither smallestUnit nor largestUnit given is a RangeError.
    temporal_range_error("new Temporal.Duration(0,0,0,0,1).round({})");
    // largestUnit finer than smallestUnit is a RangeError.
    temporal_range_error("new Temporal.Duration(0,0,0,0,1).round({ smallestUnit: 'hour', largestUnit: 'minute', relativeTo: new Temporal.PlainDate(2020,1,1) })");
    // Calendar units without relativeTo is a RangeError.
    temporal_range_error("new Temporal.Duration(0,5).round({ smallestUnit: 'month' })");
}

#[test]
fn zoned_until_since_calendar_largest_unit() {
    // ZonedDateTime difference with a calendar largestUnit.
    temporal_result("Temporal.ZonedDateTime.from('2020-01-01T00:00[UTC]').until('2021-03-01T00:00[UTC]', { largestUnit: 'year' }).toString()", "P1Y2M");
    temporal_result("Temporal.ZonedDateTime.from('2020-01-01T00:00[UTC]').until('2020-02-15T00:00[UTC]', { largestUnit: 'month' }).toString()", "P1M14D");
    temporal_result("Temporal.ZonedDateTime.from('2020-01-01T00:00[UTC]').until('2020-01-20T00:00[UTC]', { largestUnit: 'week' }).toString()", "P2W5D");
    // A calendar largestUnit with a time-of-day remainder.
    temporal_result("Temporal.ZonedDateTime.from('2020-01-01T00:00[UTC]').until('2021-03-01T06:30[UTC]', { largestUnit: 'year' }).toString()", "P1Y2MT6H30M");
    // since is the negated until.
    temporal_result("Temporal.ZonedDateTime.from('2021-03-01T00:00[UTC]').since('2020-01-01T00:00[UTC]', { largestUnit: 'year' }).toString()", "P1Y2M");
    // Invalid largestUnit string is a RangeError.
    temporal_range_error("new Temporal.ZonedDateTime(0n,'UTC').until(new Temporal.ZonedDateTime(1n,'UTC'), { largestUnit: 'bogus' })");
    // largestUnit finer than smallestUnit is a RangeError.
    temporal_range_error("new Temporal.ZonedDateTime(0n,'UTC').until(new Temporal.ZonedDateTime(1n,'UTC'), { largestUnit: 'hour', smallestUnit: 'year' })");
    // Weeks and months never coexist in the output (largestUnit month -> no weeks).
    temporal_result("Temporal.ZonedDateTime.from('2020-01-01T00:00[UTC]').until('2020-02-20T00:00[UTC]', { largestUnit: 'month' }).toString()", "P1M19D");
}

#[test]
fn plain_date_until_since_calendar_units() {
    // built-ins/Temporal/PlainDate/prototype/until/basic.js
    temporal_result("new Temporal.PlainDate(1997, 12, 1).until(new Temporal.PlainDate(2001, 6, 18), { largestUnit: 'years' }).toString()", "P3Y6M17D");
    temporal_result("new Temporal.PlainDate(2000, 1, 1).until(new Temporal.PlainDate(2000, 10, 7), { largestUnit: 'weeks' }).toString()", "P40W");
    temporal_result(
        "new Temporal.PlainDate(2000, 1, 1).until(new Temporal.PlainDate(2000, 10, 7)).toString()",
        "P280D",
    );
    // rounding-relative.js: months count against the unconstrained day.
    temporal_result("Temporal.PlainDate.from('2019-01-31').until('2019-03-30', { largestUnit: 'months' }).toString()", "P1M30D");
    temporal_result("Temporal.PlainDate.from('2019-03-30').until('2019-01-31', { largestUnit: 'months' }).toString()", "-P1M28D");
    // since measures from the receiver too, then negates.
    temporal_result("Temporal.PlainDate.from('2019-01-31').since('2019-03-30', { largestUnit: 'months' }).toString()", "-P1M30D");
    temporal_result("Temporal.PlainDate.from('2019-01-01').until('2019-02-15', { smallestUnit: 'months', roundingMode: 'halfExpand' }).toString()", "P2M");
    temporal_result("Temporal.PlainDate.from('2019-02-15').until('2019-01-01', { smallestUnit: 'months', roundingMode: 'halfExpand' }).toString()", "-P1M");
    // A month that would end past a shorter month's last day is not whole.
    temporal_result("Temporal.PlainDate.from('2020-01-31').until('2020-02-29', { largestUnit: 'months' }).toString()", "P29D");
    temporal_result("Temporal.PlainDate.from('2020-03-31').until('2020-02-29', { largestUnit: 'months' }).toString()", "-P1M");
    // since negates the rounding mode: floor of the positive span.
    temporal_result("Temporal.PlainDate.from('2019-02-15').since('2019-01-01', { smallestUnit: 'months', roundingMode: 'floor' }).toString()", "P1M");
    temporal_result("Temporal.PlainDate.from('2019-01-01').since('2019-02-15', { smallestUnit: 'months', roundingMode: 'floor' }).toString()", "-P2M");
    // Time units are outside the date unit group.
    temporal_range_error("new Temporal.PlainDate(2000, 1, 1).until(new Temporal.PlainDate(2000, 1, 2), { smallestUnit: 'hour' })");
    temporal_range_error("new Temporal.PlainDate(2000, 1, 1).until(new Temporal.PlainDate(2000, 1, 2), { largestUnit: 'day', smallestUnit: 'month' })");
}

#[test]
fn plain_date_difference_reads_options_in_order() {
    temporal_result("const log = []; const options = { get largestUnit() { log.push('largestUnit'); }, get roundingIncrement() { log.push('roundingIncrement'); }, get roundingMode() { log.push('roundingMode'); }, get smallestUnit() { log.push('smallestUnit'); } }; new Temporal.PlainDate(2000, 1, 1).since(new Temporal.PlainDate(2000, 1, 1), options); log.join()", "largestUnit,roundingIncrement,roundingMode,smallestUnit");
}

#[test]
fn plain_year_month_until_since() {
    // built-ins/Temporal/PlainYearMonth/prototype/since/roundingmode-halfExpand.js
    temporal_result("new Temporal.PlainYearMonth(2021, 9).since(new Temporal.PlainYearMonth(2019, 1), { smallestUnit: 'years', roundingMode: 'halfExpand' }).toString()", "P3Y");
    temporal_result("new Temporal.PlainYearMonth(2019, 1).since(new Temporal.PlainYearMonth(2021, 9), { smallestUnit: 'years', roundingMode: 'halfExpand' }).toString()", "-P3Y");
    temporal_result("new Temporal.PlainYearMonth(2021, 9).since(new Temporal.PlainYearMonth(2019, 1), { smallestUnit: 'months', roundingMode: 'halfExpand' }).toString()", "P2Y8M");
    temporal_result("new Temporal.PlainYearMonth(2019, 1).until(new Temporal.PlainYearMonth(2021, 9), { largestUnit: 'months' }).toString()", "P32M");
    // Weeks and days are disallowed for a year and month.
    temporal_range_error("new Temporal.PlainYearMonth(2019, 1).until(new Temporal.PlainYearMonth(2021, 9), { largestUnit: 'weeks' })");
    temporal_range_error("new Temporal.PlainYearMonth(2019, 1).until(new Temporal.PlainYearMonth(2021, 9), { smallestUnit: 'days' })");
}
