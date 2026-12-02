import math, random, subprocess, struct, collections, sys
from functools import cache

MAX_BITS = (2047 << 52) - 1
SCALE = 1 << 1075
ALPHABET = '0123456789abcdefghijklmnopqrstuvwxyz'

@cache
def grid(r, q):
    return (pow(r, q), 1) if q >= 0 else (1, pow(r, -q))

def scaled(bits):
    exponent, fraction = divmod(bits, 1 << 52)
    if not exponent: return fraction * 2
    return ((1 << 52) + fraction) << exponent

def bucket(v, r):
    q = int((v.bit_length() - 1076) / math.log2(r))
    while True:
        a,b = grid(r,q)
        if v*b >= SCALE*a: break
        q -= 1
    while True:
        a,b = grid(r,q+1)
        if v*b < SCALE*a: return q
        q += 1

def expected(bits,r,stats):
    x = scaled(bits)
    lo = (scaled(bits-1) + x) // 2
    hi = (scaled(bits+1) + x) // 2
    exclusive = bits & 1
    bucket_min, bucket_max = bucket(lo,r), bucket(hi,r)
    stats['crossing'] += bucket_min != bucket_max
    bins = range(bucket_min, bucket_max+1)

    def brackets(k):
        for p in bins:
            a,b = grid(r,p+1-k)
            d = SCALE*a
            low = max(pow(r,k-1), (lo*b+d-1+exclusive)//d)
            high = min(pow(r,k)-1, (hi*b-exclusive)//d)
            if low <= high:
                yield a,b,d,low,high,p+1

    kmin,kmax = 1,57
    while kmin < kmax:
        k = (kmin+kmax)//2
        if next(brackets(k), None):
            kmax = k
        else:
            kmin = k + 1
    k = kmin
    candidates = []
    for a,b,d,low,high,n in brackets(k):
        f = (x*b)//d
        for s in {max(low, min(high, f)), max(low, min(high, f+1))}:
            distance = abs(s*d-x*b)
            candidates.append((distance,b,s,n))
    assert candidates, (bits,r)
    def cmp_once(current, challenger):
        cd, cb, cs, cn = current
        dd, db, ds, dn = challenger
        dif = dd*cb-cd*db
        stats['distance_ties'] += dif == 0
        if dif == 0:
            if ds%2 != cs%2: return challenger if ds%2 == 0 else current
            stats['same_parity_ties'] += 1
            ca, cb = grid(r,cn-k)
            da, db = grid(r,dn-k)
            dif = ds*da*cb-cs*ca*db
        return challenger if dif < 0 else current
    winner = candidates[0]
    for c in candidates[1:]: winner = cmp_once(winner,c)
    _,_,s,n = winner
    digits = ''
    while s:
        s,digit = divmod(s,r)
        digits = ALPHABET[digit] + digits
    assert len(digits) == k
    if r==10 and not -5 <= n <= 21:
        return digits[0]+('.'+digits[1:] if k>1 else '')+f'e{n-1:+}'
    if n<=0: return '0.'+'0'*(-n)+digits
    if n>=k: return digits+'0'*(n-k)
    return digits[:n]+'.'+digits[n:]

def bits_for(x):
    return int.from_bytes(struct.pack('>d',x),'big')

def cases():
    rng = random.Random(0xe9a7f)
    for i in range(200000):
        yield rng.randrange(1,MAX_BITS+1), rng.randrange(2,37)
    for r in range(2,37):
        for exponent in range(2047):
            for f in [0,1,(1<<52)-1]:
                b=(exponent<<52)|f
                if b: yield b,r
        for b in range(1,1025):
            yield b,r
            yield MAX_BITS+1-b,r
        for p in range(-1074,1024):
            try: b = bits_for(r**p if p<0 else float(r**p))
            except OverflowError: continue
            if b:
                for j in range(-2,3):
                    if 0<b+j<=MAX_BITS: yield b+j,r

def tie_cases():
    rng = random.Random(0x110F52)
    for r in range(2,37):
        v2 = (r & -r).bit_length()-1
        for m in range(1,7):
            for exponent in range(47,54):
                for _ in range(100):
                    numerator = rng.randrange(1 << exponent, 1 << (exponent+1)) | 1
                    yield bits_for(math.ldexp(numerator, -v2*m-1)),r
items = list(dict.fromkeys(tie_cases() if len(sys.argv)>1 else cases()))
data = ''.join(f'{b:x} {r}\n' for b,r in items)
res = subprocess.run(['./driver'], input=data, encoding='ascii', stdout=subprocess.PIPE, check=True, timeout=90)
lines = res.stdout.splitlines()
assert len(lines) == len(items)
stats=collections.Counter()
for (bits, radix), observed in zip(items,lines):
    guess=expected(bits,radix,stats)
    assert guess == observed, (hex(bits),radix,guess,observed)
print(len(items), 'finite positive magnitude/radix pairs verified against exact interval enumeration', stats)
