---
id: json-text-parser-leading-zero
kind: hole
about: [JSONTEXT-NUMBER-1, JSONTEXT-EVENTS-1, JSONTEXT-FUEL-1]
found-by: adversary-checks
class: check-gap
status: resolved
applied: [json-text-parser]
evidence: [spec/holes/evidence/json-text-parser/original-mutation.json, spec/holes/evidence/json-text-parser/semantic-mutants.json, gen/json-text-parser/check/checks.rs, gen/json-text-parser/mutation.json]
---

# Leading zero must fail before emitting a Number event

The original checks observed the final syntax error for a digit after a leading zero.
The mutation that skipped a second zero survived because it could emit a Number
event for the prefix and then report the same syntax error during a later advance.
That extra event can cause a consumer to start conversion or retain a value for
a lexeme the scanner should have already rejected.

## Resolution

The directed check observes the immediate outcome for a root `00`, root `-00`,
and nested `[00]`. At the exact balance it requires Syntax at the second zero
before any Number event. At one credit short it requires Fuel before that unit
is read. Both results remain latched with a replenished balance.
The materialized mutation produced a normal failed check and the isolated mutation
rerun killed it.

The mechanical decoded-length decrement panics on unsigned subtraction and
produces no valid test verdict. The semantic alternate that leaves decoded length
unchanged yields an ordinary failed assertion and is counted as a kill.
