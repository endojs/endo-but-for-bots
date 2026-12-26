"""Generated supplemental profiles: suites whose cases are tables or strings
inside C++, Go, Rust, JSON or JavaScript test files, not scripts.

Each generator reads its profile's pinned files and returns `Case`s: a path
under test/<profile>/, the case's flags, and a script of checks. The build
prepends profiles/checks.js, which records each failing check and throws
once, after every check ran (profiles/README.md § Generated profiles).

The expected values come from the upstream tables, re-derived here
independently of Iron Horse: operands are built from their IEEE-754 bits,
BigInts from decimal literals, and decimal spellings by the ECMA-262 rules.
"""

import json
import re
import struct
from decimal import Decimal
from fractions import Fraction

# The double_conversion tables hold 100,000 rows each; a case checks a
# batch of this many rows, so one failing row fails its batch.
BATCH = 500


class Case:
    def __init__(self, path, body, flags=("raw",), negative=None, source=None):
        self.path = path
        self.source = source
        self.body = body
        self.flags = list(flags)
        self.negative = negative


def js(value):
    """A JavaScript string literal for a Python string."""
    return json.dumps(value, ensure_ascii=True)


def double(value):
    """A JavaScript expression for the binary64 `value`, built from its bits
    so that the check does not depend on the engine's number parser."""
    bits = struct.unpack(">Q", struct.pack(">d", value))[0]
    return f"__double__(0x{bits >> 32:08x}, 0x{bits & 0xFFFFFFFF:08x})"


def from_bits(bits):
    return struct.unpack(">d", struct.pack(">Q", bits))[0]


def shortest_spelling(negative, digits, point):
    """Number::toString (ECMA-262 6.1.6.1.20) of 0.digits x 10^point."""
    if digits == "0":
        return "0"
    k = len(digits)
    n = point
    if k <= n <= 21:
        text = digits + "0" * (n - k)
    elif 0 < n <= 21:
        text = digits[:n] + "." + digits[n:]
    elif -6 < n <= 0:
        text = "0." + "0" * -n + digits
    else:
        e = n - 1
        text = digits[0] + ("." + digits[1:] if k > 1 else "")
        text += "e" + ("+" if e >= 0 else "-") + str(abs(e))
    return ("-" if negative else "") + text


def repr_digits(value):
    """The shortest round-trip digits and point of a finite nonzero double,
    from Python's repr (also shortest, nearest, ties to even)."""
    _, digits, exponent = Decimal(repr(abs(value))).normalize().as_tuple()
    digits = "".join(map(str, digits))
    return digits, len(digits) + exponent


def check(case_id, expression, expected):
    return f"__check__({js(case_id)}, function () {{ return {expression}; }}, {expected});\n"


# --- ryu: Number.prototype.toString of each ASSERT_D2S operand.

RYU_TEST = re.compile(r"^TEST\(D2sTest, (\w+)\) \{$")
RYU_ASSERT = re.compile(r'^ASSERT_D2S\("([^"]*)", (.*)\);$')
MAX_MANTISSA = (1 << 53) - 1


def ryu_unsigned(text):
    text = text.strip()
    if text.startswith("0x"):
        return int(text[2:].rstrip("u"), 16)
    return int(text)


def ryu_operand(expression):
    """The binary64 bits of an ASSERT_D2S operand. ieeeParts2Double ORs a
    53-bit mantissa into the exponent's low bit, as upstream does."""
    if expression.startswith("int64Bits2Double("):
        return ryu_unsigned(expression[len("int64Bits2Double(") : -1])
    if expression.startswith("ieeeParts2Double(false, "):
        exponent, mantissa = expression[len("ieeeParts2Double(false, ") : -1].split(", ")
        mantissa = MAX_MANTISSA if mantissa == "maxMantissa" else ryu_unsigned(mantissa)
        return (ryu_unsigned(exponent) << 52) | mantissa
    if " + " in expression:
        a, b = expression.split(" + ")
        value = float(a) + float(b)
    else:
        value = {"NAN": float("nan"), "INFINITY": float("inf"), "-INFINITY": float("-inf")}.get(
            expression
        )
        if value is None:
            value = float(expression)
    return struct.unpack(">Q", struct.pack(">d", value))[0]


def ryu_spelling(upstream):
    if upstream in ("NaN", "Infinity", "-Infinity"):
        return upstream
    negative = upstream.startswith("-")
    significand, exponent = upstream.lstrip("-").split("E")
    first, _, rest = significand.partition(".")
    digits = (first + rest).rstrip("0") or "0"
    return shortest_spelling(negative, digits, int(exponent) + 1)


def ryu(files):
    cases = []
    seen = {}
    family = None
    for number, line in enumerate(files["ryu/tests/d2s_test.cc"].splitlines(), 1):
        line = line.split("//")[0].strip()
        match = RYU_TEST.match(line)
        if match:
            family = match.group(1)
            continue
        if line == "}":
            family = None
            continue
        match = RYU_ASSERT.match(line)
        if not match or family is None:
            continue
        upstream, expression = match.groups()
        bits = ryu_operand(expression)
        if upstream != "NaN" and struct.unpack(">Q", struct.pack(">d", float(upstream)))[0] != bits:
            raise ValueError(f"ryu line {number}: {upstream} is not {expression}")
        if bits in seen:
            # A repeated operand is checked once, at its first line.
            if seen[bits] != upstream:
                raise ValueError(f"ryu line {number}: two spellings for one operand")
            continue
        seen[bits] = upstream
        case_id = f"{family}/{number:03}"
        operand = "NaN" if upstream == "NaN" else double(from_bits(bits))
        body = f"// d2s_test.cc:{number}: ASSERT_D2S({js(upstream)}, {expression})\n"
        body += check(case_id, f"String({operand})", js(ryu_spelling(upstream)))
        cases.append(Case(f"{case_id}.js", body))
    return cases


# --- fast_float: parseFloat of javascript_fmt.cpp's accept lists.

FAST_FLOAT_ROW = re.compile(r'\{"([^"]*)", \{([^,{}]+), "([^"]*)"\}\}')


def fast_float(files):
    source = files["tests/javascript_fmt.cpp"]
    cases = []
    for table in ("accept", "accept_sloppy"):
        start = source.index(f"std::vector<AcceptedValue> const {table}{{")
        end = source.index("};", start)
        for index, (text, value, junk) in enumerate(FAST_FLOAT_ROW.findall(source[start:end]), 1):
            expected = float(value)
            case_id = f"{table}/{index:03}"
            body = f"// javascript_fmt.cpp {table}: {{{js(text)}, {{{value}, {js(junk)}}}}}\n"
            body += check(case_id, f"parseFloat({js(text)})", double(expected))
            cases.append(Case(f"{case_id}.js", body))
    return cases


# --- go_big: BigInt arithmetic and formatting from int_test.go's tables.

GO_TABLES = ("divisionSignsTests", "quoTests", "rshTests", "lshTests", "bitwiseTests", "notTests")


def go_rows(source, name):
    """The rows of `var name = []...{ ... }` as lists of field strings."""
    start = source.index(f"var {name} = []")
    brace = source.index("{", start)
    if "struct" in source[start:brace]:
        # An anonymous struct type's fields come first: `[]struct {...}{`.
        brace = source.index("}{", start) + 1
    start = brace + 1
    rows, depth, field, fields = [], 0, "", []
    i = start
    while True:
        char = source[i]
        if char == '"':
            end = source.index('"', i + 1)
            field += source[i : end + 1]
            i = end + 1
            continue
        if char == "/" and source[i + 1] == "/":
            i = source.index("\n", i)
            continue
        if char == "{":
            depth += 1
            field, fields = "", []
        elif char == "}":
            if depth == 0:
                return rows
            depth -= 1
            fields.append(field.strip())
            rows.append([f for f in fields if f])
            field = ""
        elif char == "," and depth == 1:
            fields.append(field.strip())
            field = ""
        elif depth == 1:
            field += char
        i += 1


def go_int(field):
    text = field.strip().strip('"')
    negative = text.startswith("-")
    text = text.lstrip("-")
    value = int(text[2:], 16) if text.startswith("0x") else int(text)
    return -value if negative else value


def bigint(value):
    return f"({value}n)" if value < 0 else f"{value}n"


def go_big(files):
    source = files["src/math/big/int_test.go"]
    cases = []

    def add(table, index, op, expression, expected):
        case_id = f"{table}/{index:02}-{op}"
        body = check(case_id, f"String({expression})", js(str(expected)))
        cases.append(Case(f"{case_id}.js", body))

    def trunc_div(x, y):
        q = abs(x) // abs(y)
        return q if (x < 0) == (y < 0) else -q

    for table in GO_TABLES:
        for index, row in enumerate(go_rows(source, table), 1):
            if table in ("divisionSignsTests", "quoTests"):
                x, y, q, r = (go_int(f) for f in row[:4])
                if trunc_div(x, y) != q or x - trunc_div(x, y) * y != r:
                    raise ValueError(f"go_big {table} row {index} is not T-division")
                add(table, index, "quo", f"{bigint(x)} / {bigint(y)}", q)
                add(table, index, "rem", f"{bigint(x)} % {bigint(y)}", r)
            elif table in ("rshTests", "lshTests"):
                x, shift, out = go_int(row[0]), int(row[1]), go_int(row[2])
                op = ">>" if table == "rshTests" else "<<"
                if (x >> shift if op == ">>" else x << shift) != out:
                    raise ValueError(f"go_big {table} row {index} disagrees")
                add(table, index, "shift", f"{bigint(x)} {op} {shift}n", out)
                # TestLshRsh: (x << s) >> s is x again.
                add(table, index, "round-trip", f"({bigint(x)} << {shift}n) >> {shift}n", x)
            elif table == "bitwiseTests":
                x, y, conj, disj, xor, and_not = (go_int(f) for f in row)
                for op, expression, expected in (
                    ("and", "&", conj),
                    ("or", "|", disj),
                    ("xor", "^", xor),
                ):
                    add(table, index, op, f"{bigint(x)} {expression} {bigint(y)}", expected)
                add(table, index, "and-not", f"{bigint(x)} & ~{bigint(y)}", and_not)
            else:
                x, out = go_int(row[0]), go_int(row[1])
                add(table, index, "not", f"~{bigint(x)}", out)
                add(table, index, "not-not", f"~~{bigint(x)}", x)
    return cases


# --- double_conversion: the three Gay tables, in batches.

DC_FIXED = re.compile(r'^\s*\{([-+.0-9e]+), (\d+), "(\d*)", (-?\d+)\},$', re.MULTILINE)
DC_SHORTEST = re.compile(r'^\s*\{([-+.0-9e]+), "(\d*)", (-?\d+)\},$', re.MULTILINE)


def round_half_up(fraction):
    return (fraction.numerator * 2 + fraction.denominator) // (fraction.denominator * 2)


def dc_fixed_expected(value, places, digits, point):
    """toFixed from dtoa mode 3's digits, and the spec's own answer (ties
    round up), or None when value is out of toFixed's decimal range."""
    if abs(value) >= 1e21:
        return None, None
    n = int(digits) * 10 ** (places + point - len(digits)) if digits else 0
    exact = round_half_up(abs(Fraction(value)) * 10**places)

    def spell(n):
        m = str(n)
        if places:
            if len(m) <= places:
                m = "0" * (places + 1 - len(m)) + m
            m = m[:-places] + "." + m[-places:]
        return ("-" if value < 0 else "") + m

    return spell(n), spell(exact)


def dc_precision_spell(negative, digits, e, p):
    if e < -6 or e >= p:
        text = digits[0] + ("." + digits[1:] if p > 1 else "")
        text += "e" + ("+" if e >= 0 else "-") + str(abs(e))
    elif e == p - 1:
        text = digits
    elif e >= 0:
        text = digits[: e + 1] + "." + digits[e + 1 :]
    else:
        text = "0." + "0" * (-(e + 1)) + digits
    return ("-" if negative else "") + text


def dc_precision_expected(value, p, digits, point):
    """toPrecision from dtoa mode 2's digits, and the spec's own answer."""
    from_table = dc_precision_spell(value < 0, digits.ljust(p, "0"), point - 1, p)
    x = abs(Fraction(value))
    e = len(str(int(x))) - 1 if x >= 1 else -len(str(int(1 / x)))
    while Fraction(10) ** e > x:
        e -= 1
    while Fraction(10) ** (e + 1) <= x:
        e += 1
    n = round_half_up(x / Fraction(10) ** (e - p + 1))
    if n == 10**p:
        n, e = 10 ** (p - 1), e + 1
    return from_table, dc_precision_spell(value < 0, str(n), e, p)


def double_conversion(files):
    cases = []
    conflicts = []
    for table in ("shortest", "fixed", "precision"):
        source = files[f"test/cctest/gay-{table}.cc"]
        checks = []
        pattern = DC_SHORTEST if table == "shortest" else DC_FIXED
        for index, row in enumerate(pattern.findall(source), 1):
            value = float(row[0])
            if table == "shortest":
                digits, point = row[1], int(row[2])
                expected = shortest_spelling(value < 0, digits, point)
                if (digits, point) != repr_digits(value):
                    conflicts.append(f"shortest/{index}")
                    continue
                expression = f"String({double(value)})"
            elif table == "fixed":
                places, digits, point = int(row[1]), row[2], int(row[3])
                expected, exact = dc_fixed_expected(value, places, digits, point)
                if expected is None or expected != exact:
                    conflicts.append(f"fixed/{index}")
                    continue
                expression = f"{double(value)}.toFixed({places})"
            else:
                p, digits, point = int(row[1]), row[2], int(row[3])
                expected, exact = dc_precision_expected(value, p, digits, point)
                if expected != exact:
                    conflicts.append(f"precision/{index}")
                    continue
                expression = f"{double(value)}.toPrecision({p})"
            checks.append(f"__same__({js(f'{table}/{index}')}, {expression}, {js(expected)});\n")
        if len(checks) < 90000:
            raise ValueError(f"double_conversion {table}: only {len(checks)} rows parsed")
        for start in range(0, len(checks), BATCH):
            batch = checks[start : start + BATCH]
            body = f"// gay-{table}.cc rows {start + 1} to {start + len(batch)} of the checked rows\n"
            cases.append(Case(f"{table}/{start // BATCH + 1:03}.js", body + "".join(batch)))
    double_conversion.conflicts = conflicts
    return cases


# --- regexpp: each literal fixture's acceptance, as a literal and through
# the RegExp constructor.

# Rejected under ES2024 and accepted under ES2025's modifiers, which
# regexpp's valid fixtures spell differently (jillclimb's conflicts.tsv).
REGEXPP_CONFLICTS = {"modifiers-invalid-2024/002", "modifiers-invalid-2024/003"}


def regexpp_pattern_level(pattern):
    """Whether a rejected literal's body is itself a pattern the RegExp
    constructor must reject: not a literal-level error, such as an empty
    body (a comment), a line terminator, or a body that ends the literal
    early or escapes its closing slash."""
    if not pattern or any(c in pattern for c in "\n\r\u2028\u2029"):
        return False
    trailing = len(pattern) - len(pattern.rstrip("\\"))
    return trailing % 2 == 0 and "/" not in pattern.replace("\\/", "")


def regexpp(files):
    fixtures = {}
    for path, text in sorted(files.items()):
        if path.startswith("test/fixtures/parser/literal/") and path.endswith(".json"):
            fixtures[path.rsplit("/", 1)[1]] = json.loads(text)
    accepted = {
        literal
        for fixture in fixtures.values()
        for literal, result in fixture["patterns"].items()
        if "ast" in result
    }
    cases = []
    conflicts = []
    for name, fixture in fixtures.items():
        for index, (literal, result) in enumerate(fixture["patterns"].items(), 1):
            case_id = f"{name[: -len('.json')]}/{index:03}"
            valid = "ast" in result
            if not valid and (literal in accepted or case_id in REGEXPP_CONFLICTS):
                # Rejected under an older ecmaVersion, accepted under a later
                # one (jillclimb's conflicts.tsv): current ECMA-262 accepts it.
                conflicts.append(case_id)
                continue
            slash = literal.rfind("/")
            pattern, flags = literal[1:slash], literal[slash + 1 :]
            body = f"// {name} #{index}, ecmaVersion {fixture['options'].get('ecmaVersion')}: {'valid' if valid else 'invalid'}\n"
            literal_source = js("(" + literal + "\n)")
            if valid:
                body += f"__accepts__({js(case_id + ' literal')}, function () {{ return (0, eval)({literal_source}); }});\n"
                body += f"__accepts__({js(case_id + ' RegExp')}, function () {{ return new RegExp({js(pattern)}, {js(flags)}); }});\n"
            else:
                body += f"__throws__({js(case_id + ' literal')}, SyntaxError, function () {{ return (0, eval)({literal_source}); }});\n"
                if regexpp_pattern_level(pattern):
                    body += f"__throws__({js(case_id + ' RegExp')}, SyntaxError, function () {{ return new RegExp({js(pattern)}, {js(flags)}); }});\n"
            cases.append(Case(f"{case_id}.js", body))
    regexpp.conflicts = conflicts
    return cases


# --- acorn: accept or reject each class-features-2022 program.

ACORN_CALL = re.compile(r"^(test|testFail)\(", re.MULTILINE)


def js_call_end(source, start):
    """The index just past the `)` that closes the call opened at start."""
    depth = 0
    i = start
    while i < len(source):
        char = source[i]
        if char in "\"'`":
            i += 1
            while source[i] != char:
                i += 2 if source[i] == "\\" else 1
        elif char in "([{":
            depth += 1
        elif char in ")]}":
            depth -= 1
            if depth == 0:
                return i + 1
        i += 1
    raise ValueError("unclosed call")


def js_string_end(source, start):
    quote = source[start]
    i = start + 1
    while source[i] != quote:
        i += 2 if source[i] == "\\" else 1
    return i + 1


def acorn(files):
    source = files["test/tests-class-features-2022.js"]
    cases = []
    conflicts = []
    for match in ACORN_CALL.finditer(source):
        kind = match.group(1)
        line = source.count("\n", 0, match.start()) + 1
        open_paren = match.end() - 1
        end = js_call_end(source, open_paren)
        call = source[open_paren:end]
        program = source[match.end() : js_string_end(source, match.end())]
        options = re.search(r"\{([^{}]*)\}\s*\)$", call)
        options = options.group(1) if options else ""
        version = re.search(r"ecmaVersion:\s*(\d+)", options)
        version = int(version.group(1)) if version else None
        module = 'sourceType: "module"' in options
        case_id = f"{line:04}"
        if kind == "testFail" and version is not None and version < 13:
            # Acorn's edition 12 rejects a class field that edition 13 and
            # current ECMA-262 accept (jillclimb's conflicts.tsv).
            conflicts.append(case_id)
            continue
        comment = f"// tests-class-features-2022.js:{line}: {kind}, {options.strip() or 'no options'}\n"
        if module:
            # The program is the module itself; a rejected one is a parse
            # negative.
            negative = None if kind == "test" else {"phase": "parse", "type": "SyntaxError"}
            text = json.loads(program) if program.startswith('"') else None
            if text is None:
                raise ValueError(f"acorn line {line}: unexpected module program")
            cases.append(Case(f"{case_id}.js", comment + text + "\n", ("module", "raw"), negative))
            continue
        if kind == "test":
            body = f"__accepts__({js(case_id)}, function () {{ (0, eval)({program}); }});\n"
        else:
            body = f"__throws__({js(case_id)}, SyntaxError, function () {{ (0, eval)({program}); }});\n"
        cases.append(Case(f"{case_id}.js", comment + body))
    acorn.conflicts = conflicts
    return cases


GENERATORS = {
    "ryu": ryu,
    "fast_float": fast_float,
    "go_big": go_big,
    "double_conversion": double_conversion,
    "regexpp": regexpp,
    "acorn": acorn,
}

# Cases a script or output profile adds beside its scripts, from all its files.
EXTRAS = {
}
