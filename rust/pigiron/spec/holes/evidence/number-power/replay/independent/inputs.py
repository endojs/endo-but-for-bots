import math,random,struct
r=random.Random(0x235a5e650c039217)
p=lambda v: int.from_bytes(struct.pack('>d',v),'big')
f=lambda v: struct.unpack('>d',v.to_bytes(8,'big'))[0]
def row(x,y): print(f'{x:016x} {y:016x}')
for n in range(1300000):
 k=n%9
 if k==0:
  x=r.choice([0x3ff3988e,0x3ffbb67a])<<32|r.getrandbits(32)
  y=p(r.uniform(-3300,3300))
 elif k in (1,2,3):
  x=0x3ff0000000000000+(r.randrange(-2**32,2**32) or 1)
  log=math.log2(f(x))
  y=p(r.uniform(-1075,1024)/log) if k>1 else p(r.uniform(-10,10)/log)
  if k==3: y=p(r.choice([-1075.,1024.,-1022.])/log)+r.randrange(-2,3)
 elif k in (4,5):
  x=0x3ff0000000000000+r.getrandbits(52)
  log=math.log2(f(x))
  y=p(r.choice([-1075.,1024.,-1022.,r.randrange(-75,75)+.5])/log)+r.randrange(-2,3)
 elif k==6:
  x=r.choice([0x3fefffffffffffff,0x3ff0000000000001,0x0010000000000000,0x4000000000000000])
  y=r.choice([0x41e0000000000000,0x43f0000000000000,0x3fe0000000000000,0x3ff8000000000000])+r.randrange(-16,17)
 elif k==7:
  x=0x3ff0000000000000+r.getrandbits(52)
  y=p(r.randrange(-1000,1000)*r.random())
 else:
  x=r.getrandbits(63) % 0x7ff0000000000000 or 1
  y=p(r.randrange(-5,5)*r.random()+0.1)
 row(x,y)
