# Native regexp frontend mutation audit

Pinned implementation hash: `1cfe0568dfcc3da428406a5fb934469e6730dba975aac9206c9487e5753ac2c7`.  
Pinned ten-check hash: `7ba7acd0a277a39b8430a8d03536351dc7841ba01b72557ab925876b9f2454fb`.

The pinned suite ran against 61 mutations, of which three were mechanical and 58 were semantic. The target recorded 37 killed, three invalid, 21 survived and zero timeouts. No mutation remained unrun. After excluding four equivalents, the mutation score is 37/54 (68.5%).

## Surviving mutations

| Mutation and location | Requirement or classification | Held-out verdict |
| --- | --- | --- |
| `S55`, `src/lib.rs:112` | REFLOOK-WORK-1 requires the zero-fuel early exit, which remains in place. Saturating subtraction at remaining > 0 is identical to ordinary subtraction. | Equivalent. |
| `S44`, `src/lib.rs:122` | REFLOOK-LIMIT-1 requires fallible allocations. Infallible Vec reserve aborts on allocator failure rather than returning Resource(Allocation). Only an actual or injected failure distinguishes this mutant. | Structural or allocator-failure evidence only. |
| `S58`, `src/lib.rs:122` | REFLOOK-LIMIT-1 forbids retrying a failed allocation. Ignoring try_reserve_exact failure allows Vec push to retry or abort. No public input forces allocation failure within the quotas, and an allocator fault hook is absent. | Structural or allocator-failure evidence only. |
| `S43`, `src/lib.rs:124` | REFLOOK-LIMIT-1 and REFLOOK-PROJECT-1 require fallible allocations and Resource(Allocation) on projection allocation failure. Only an actual or injected failure distinguishes this mutant. | Structural or allocator-failure evidence only. |
| `S19`, `src/lib.rs:437` | REFLOOK-NORMAL-1 selects the first introducer. All three deferral recording sites encounter increasing introducer offsets, so retaining only the first is sufficient. | Equivalent. |
| `S54`, `src/lib.rs:466` | REFLOOK-UNCHECKED-1 and REFLOOK-WORK-1 terminate after the (?< introducer. (?<x must not consume x. | Baseline passed, mutant killed by `adv-frontend-check-audit::named_capture_stops_before_name_text`. |
| `S29`, `src/lib.rs:471` | REFLOOK-CONTROL-1 makes a completed modifier group an atom. (?i:a){2}? reports Deferred(Modifiers) after consuming the quantifier. | Baseline passed, mutant killed by `adv-frontend-check-audit::scoped_modifier_production_remains_quantifiable`. |
| `S37`, `src/lib.rs:477` | REFLOOK-LIMIT-1 includes modifier groups in the recognized-opener depth cap. The 257th opener (?i: after 256 plain groups returns Depth before its body. | Baseline passed, mutant killed by `adv-frontend-check-audit::first_modifier_opener_at_depth_257_hits_depth_cap`. |
| `S21`, `src/lib.rs:516` | REFLOOK-CONTROL-1 prohibits duplicate disabled letters after the colon. (?i-mm:a)(?< must stop with Pattern at the modifier opener. | Baseline passed, mutant killed by `adv-frontend-check-audit::repeated_disabled_letters_fail_after_colon`. |
| `S25`, `src/lib.rs:521` | REFLOOK-CONTROL-1 requires only the combined list to be nonempty. (?i-:a) is syntactically valid and returns Deferred(Modifiers). | Baseline passed, mutant killed by `adv-frontend-check-audit::enabled_only_modifiers_allow_trailing_minus`. |
| `S11`, `src/lib.rs:573` | REFLOOK-DECIMAL-1 represents zero as an empty significant digit span. \1 with no captures must have zero CompareDigit events. | Baseline passed, mutant killed by `adv-frontend-check-audit::zero_capture_count_has_no_significant_digits`. |
| `S10`, `src/lib.rs:733` | REFLOOK-DECIMAL-1 explicitly prescribes saturation at 1,048,577. Saturating at 65,536 changes intermediate values but no native public result: the exact comparison remains independent and admission cannot emit a slot above 63. Structural only. | Structural or allocator-failure evidence only. |
| `S47`, `src/lib.rs:799` | REFLOOK-CLASS-1 no-dash continuation cannot present a raw dash followed by another raw dash and a valid endpoint: the preceding eligible atom would take the first dash as its separator. The guard changes no reachable range selection. | Equivalent. |
| `6a6208315143179d`, `src/lib.rs:807` | REFLOOK-CLASS-1 allows equal endpoints. [a-a] must project Range(97,97). | Baseline passed, mutant killed by `adv-frontend-check-audit::equal_range_endpoints_remain_valid`. |
| `S50`, `src/lib.rs:807` | REFLOOK-CLASS-1 allows equal endpoints. [a-a] must project Range(97,97). Duplicate of mechanical mutant. | Baseline passed, mutant killed by `adv-frontend-check-audit::equal_range_endpoints_remain_valid`. |
| `S49`, `src/lib.rs:810` | REFLOOK-CLASS-1 restarts ClassContents after a range. [a-b--z] must emit a–b then dash–z. | Baseline passed, mutant killed by `adv-frontend-check-audit::raw_dash_can_start_range_after_previous_range`. |
| `S48`, `src/lib.rs:813` | REFLOOK-CLASS-1 no-dash continuation cannot present a raw dash followed by another raw dash and a valid endpoint: the preceding eligible atom would take the first dash as its separator. Resetting the continuation after a singleton changes no native result. | Equivalent. |
| `S30`, `src/lib.rs:837` | REFLOOK-PATTERN-1 and REFLOOK-NORMAL-1 require (?:)* to project Repeat followed by Empty. | Baseline passed, mutant killed by `adv-frontend-check-audit::empty_plain_group_is_still_a_quantifiable_atom`. |
| `S14`, `src/lib.rs:842` | REFLOOK-CONTROL-1 requires immediate quantifier lookahead rejection after lookbehind. (?<=a){2} or (?<!a)* must give Pattern before reading quantifier. | Baseline passed, mutant killed by `adv-frontend-check-audit::lookbehind_rejects_well_formed_quantifier_at_lookahead`. |
| `S05`, `src/lib.rs:886` | REFLOOK-REFERENCE-1 and REFLOOK-WORK-1 prohibit postpass work on incomplete grammar. \1( exposes the extra CheckReference or a Fuel error. | Baseline passed, mutant killed by `adv-frontend-check-audit::unclosed_group_never_checks_pending_reference`. |
| `S42`, `src/lib.rs:928` | REFLOOK-PROJECT-1 forbids any allocation before the first Project. Eager reserve at zero fuel is invisible if allocation succeeds. Structural or allocator-observed only. | Structural or allocator-failure evidence only. |

## Invalid pinned verdicts

- `046d26eacbf2d622` increments the decimal-count index from 7 to 8 on any nonzero capture count, producing an out-of-bounds panic.
- `d9532563210bdcb0` decrements the Emit capture counter from zero on the first capture, producing checked-build underflow.
- `S41` charges Project per class member. The pinned suite did not preserve a valid all-test verdict. Running only the independent held-out checks preserves a behavioral verdict and kills it. See `projection-verdict.log`.

## Evidence

- `baseline-mutation.log` records the 60-mutation original batch. `muted-mutation.log` records the explicit conditional-reservation-error mutation S58. `classified.log` and the copied unit's `mutation.json` record the cumulative outcome.
- `held-out-mutation.log` records the passed unmutated baseline and all 12 kills using the original suite plus `adv-frontend-check-audit.rs`. Equal-endpoint rejection is represented by both the mechanical edit and S50.
- `extra.json` reproduces the 58 semantic mutations. The pinned original source and check were not edited.

The weakest observed areas were REFLOOK-CONTROL-1 modifier and lookbehind cases, REFLOOK-REFERENCE-1 syntax precedence, REFLOOK-DECIMAL-1 zero significant length, REFLOOK-CLASS-1 range continuation and equal endpoints, REFLOOK-NORMAL-1 empty atom grouping, REFLOOK-UNCHECKED-1 stopping offsets, and REFLOOK-LIMIT-1 / REFLOOK-PROJECT-1 allocation-path observability. Fault injection and allocator observation were not available through the public safe-Rust check profile.
