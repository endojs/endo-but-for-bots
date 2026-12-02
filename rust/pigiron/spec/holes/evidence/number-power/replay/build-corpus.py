import hashlib, math, random, struct, subprocess
from pathlib import Path
out=Path.cwd()
checks=Path(__file__).resolve().parent
r=random.Random(0x50494749524F4E)
def bits(x): return struct.unpack('>Q',struct.pack('>d',x))[0]
def val(x): return struct.unpack('>d',x.to_bytes(8,'big'))[0]
base_one=bits(1.0)
pairs=[]
for i in range(20_000):
 x=r.randrange(1,0x7ff0000000000000)
 pairs.append((x, r.choice([bits(0.5),bits(-0.5),bits(2),bits(-1)])))
 pairs.append((x, bits(r.uniform(-1076,1026)/math.log2(val(x))) if x!=base_one else bits(3)))
 near=base_one+r.choice([-1,1])*r.randrange(1,1<<25)
 pairs.append((near,bits(r.choice([-1,1])*math.ldexp(r.random()+1, r.randrange(28,65)))))
 pairs.append((x,r.randrange(1,0x7ff0000000000000)|(r.getrandbits(1)<<63)))
source=''.join(f'{a:016x} {b:016x}\n' for a,b in pairs)
reference=subprocess.run([str(out/'reference')],input=source,text=True,capture_output=True,check=True)
expected=reference.stdout.splitlines()
assert len(expected)==len(pairs)
corpus=bytearray()
for line in (checks/'vectors.txt').read_text().splitlines():
 corpus.extend(struct.pack('>QQQ',*(int(v,16) for v in line.split())))
for line in (checks.parent/'initial-mismatches.txt').read_text().splitlines():
 line=line.partition(":")[2]
 if line.startswith('power-probe '):
  _,a,b,c,actual = line.split()
  assert c!=actual
  corpus.extend(struct.pack('>QQQ',*(int(v,16) for v in [a,b,c])))
for (a,b),c in zip(pairs,expected): corpus.extend(struct.pack('>QQQ',a,b,int(c,16)))
(out/'cases.bin').write_bytes(corpus)
print(len(corpus)//24,hashlib.sha256(corpus).hexdigest())
