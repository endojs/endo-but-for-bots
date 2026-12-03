"""Emit Rust fixtures using Python's independent arbitrary-size integer arithmetic."""

from random import Random

rng = Random(0xB17A71)

def rand_int(bits, negative):
    magnitude = rng.getrandbits(bits) | (1 << (bits - 1))
    return -magnitude if negative else magnitude

def divide(x, y):
    q = abs(x) // abs(y)
    if (x < 0) != (y < 0):
        q = -q
    r = x - y * q
    assert abs(r) < abs(y)
    assert r == 0 or (r < 0) == (x < 0)
    return x, y, q, r

def signed_hex(value):
    return format(value, "x")

def emit(name, rows, final_is_order=False):
    print(f"\nconst {name}: &str = \"\\")
    lines = []
    for row in rows:
        if final_is_order:
            *row, order = row
            line = " ".join(map(signed_hex, row)) + f" {order}"
        else:
            line = " ".join(map(signed_hex, row))
        lines.append(line)
    print("\n".join(lines) + '\";')

print("\n// Embedded fixtures generated with Python integers and Random(0xB17A71).")
print("// Division uses abs(x) // abs(y), sign application, then x - y*q.")
div_cases = []
for i in range(96):
    x_bits = 1 + rng.randrange(512)
    y_bits = 1 + rng.randrange(x_bits if i % 4 else 512)
    div_cases.append(divide(rand_int(x_bits, bool(i & 1)), rand_int(y_bits, bool(i & 2))))
div_cases.extend(divide(rand_int(x, bool(i & 1)), rand_int(y, bool(i & 2))) for i, (x, y) in enumerate(
    [(1, 1), (512, 512), (512, 1), (32, 512), (256, 32), (33, 32), (33, 33), (511, 510)]
))
dense = (1 << 4241) - 1
sparse = (1 << 4099) + (1 << 2049) + 3
div_cases.extend(divide(x, y) for x, y in [
    (dense, sparse),
    (-sparse, (1 << 4096) + 1),
    (sparse, -dense),
    (-dense, -((1 << 4193) - 1)),
    (sparse * ((1 << 170) + 1), sparse),
])
emit("DIVISION_CORPUS", div_cases)

def arithmetic(x, y):
    return x, y, x + y, x - y, x * y, (x > y) - (x < y)

cases = [(rand_int(1 + rng.randrange(512), bool(i & 1)), rand_int(1 + rng.randrange(512), bool(i & 2))) for i in range(24)]
cases.extend([(dense, -sparse), (-dense, -dense), (sparse, -sparse), (sparse, 0), (0, -sparse), (0, 0)])
emit("ARITHMETIC_CORPUS", [arithmetic(x, y) for x, y in cases], final_is_order=True)
