---
id: ecma262-bigint-arithmetic
kind: upstream
source: ecmascript:spec.html
section: The BigInt Type and arithmetic/comparison numeric methods
lines: 2523-2721
sha256: 07c31632c72b571b2a862beabbd7b4743fa3e06c2560b5bbf8bedac292491dfb
affects: [BIGINT-ARITH-EXACT-1, BIGINT-ARITH-DIV-1]
---

The source repository revision recorded by PigIron is
`84b38ad852ff426795fa29cebc06949027336c64`.
The corresponding public edition is ECMA-262, 16th edition, June 2025.
The leaf implements the following clauses.

| Clause | Numeric method | Contract |
| --- | --- | --- |
| [6.1.6.2.1][neg] | BigInt::unaryMinus | Exact additive inverse |
| [6.1.6.2.4][mul] | BigInt::multiply | Exact product |
| [6.1.6.2.5][div] | BigInt::divide | Zero divisor RangeError and truncation toward zero |
| [6.1.6.2.6][rem] | BigInt::remainder | Zero divisor RangeError and exact dividend minus divisor times truncated quotient |
| [6.1.6.2.7][add] | BigInt::add | Exact sum |
| [6.1.6.2.8][sub] | BigInt::subtract | Exact difference |
| [6.1.6.2.12][lt] | BigInt::lessThan | Mathematical order |
| [6.1.6.2.13][eq] | BigInt::equal | Mathematical equality |

The remaining clauses in this span inform the [guest integration roadmap](../nodes/bigint-integration-roadmap.md).

[neg]: https://262.ecma-international.org/16.0/#sec-numeric-types-bigint-unaryMinus
[mul]: https://262.ecma-international.org/16.0/#sec-numeric-types-bigint-multiply
[div]: https://262.ecma-international.org/16.0/#sec-numeric-types-bigint-divide
[rem]: https://262.ecma-international.org/16.0/#sec-numeric-types-bigint-remainder
[add]: https://262.ecma-international.org/16.0/#sec-numeric-types-bigint-add
[sub]: https://262.ecma-international.org/16.0/#sec-numeric-types-bigint-subtract
[lt]: https://262.ecma-international.org/16.0/#sec-numeric-types-bigint-lessThan
[eq]: https://262.ecma-international.org/16.0/#sec-numeric-types-bigint-equal
