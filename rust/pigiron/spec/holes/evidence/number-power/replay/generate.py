import pathlib, random, re, struct, subprocess, hashlib
from itertools import product
root=pathlib.Path(__file__).resolve().parents[5]
node=(root/'spec/nodes/number-power.md').read_text()
vectors=re.findall(r'\| `([0-9a-f]{16})` \| `([0-9a-f]{16})` \| `([0-9a-f]{16})` \|',node)
def bits(x): return int.from_bytes(struct.pack('>d', x), 'big')
seed=0xdcc0b400b856fd2b
rng=random.Random(seed)
ranges=[0x3ff3988f00000000,0x3ffbb67a00000000]
limits=[bits(n) for n in [-1075.,-1074.,-1022.,1024.]]
groups = {
 'reduction_intervals': [(x+d,bits(y)) for x,d,y in product(ranges,[-1,0,1],[-9.125,0.3,13.75])],
 'reconstruction_and_scale': [(bits(2.),y+d) for y,d in product(limits,[-2,-1,0,1,2])] +
     [(x,bits(y)) for x,y in product([1,3,0x000fffffffffffff,0x0010000000000000,0x0010000000000001,0x7fefffffffffffff],
         [0.125,-0.75,1.,-1.,2.,0.5])] + [(bits(2.),y+d) for y,d in product([bits(-0.5),bits(0.5)],[-1,0,1])],
 'large_exponent_reduction': [(x,y+d|s) for x,y,d,s in product(
     [0x3feffffeffffffff,0x3fefffffffffffff,0x3ff0000000000001,0x3ff0000100000000],
     [0x41e0000100000000,0x43f0000100000000],[-1,0],[0,1<<63])] +
     [(0x3ff0000000000001,bits(2.**52)), (0x3fefffffffffffff,bits(-2.**53))],
 'deterministic_sample': [(rng.randrange(0x3fd0000000000000,0x4010000000000000),
                           rng.randrange(0x3ec0000000000000,0x4080000000000000)|(rng.getrandbits(1)<<63)) for _ in range(40)],
}
hard=[]
for line in pathlib.Path('pow.wc').read_text().splitlines():
 data=line.partition('#')[0].strip()
 if data:
  hard.append(tuple(bits(float.fromhex(x)) for x in data.split(',')))
 if len(hard)==24: break
groups['core_math_inputs']=hard
all_triples=[]
def literal(n): return '0x'+'_'.join(f'{n:016x}'[i:i+4] for i in range(0,16,4))
def emit(name, triples):
 all_triples.extend(triples)
 print(f'const {name.upper()}: &[Vector] = &[')
 for t in triples: print('    ('+', '.join(map(literal,t))+'),')
 print('];\n')
print('type Vector = (u64, u64, u64);\n')
emit('classification_vectors',[tuple(int(n,16) for n in t) for t in vectors[:23]])
emit('specified_finite_vectors',[tuple(int(n,16) for n in t) for t in vectors[23:]])
for name,pairs in groups.items():
 inp=''.join(f'{a:016x} {b:016x}\n' for a,b in pairs)
 out=subprocess.check_output(['./reference'],input=inp,text=True).splitlines()
 emit(name,[(*pair,int(y,16)) for pair,y in zip(pairs,out,strict=True)])
raw=''.join(' '.join(f'{n:016x}' for n in t)+'\n' for t in all_triples)
pathlib.Path('vectors.txt').write_text(raw)
print(f'// {len(all_triples)} triples. SHA-256 of the lowercase, space-separated, LF-terminated hexadecimal rows:')
print(f'// {hashlib.sha256(raw.encode()).hexdigest()}')
