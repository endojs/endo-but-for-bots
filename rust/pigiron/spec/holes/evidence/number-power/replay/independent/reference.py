import pathlib,re
d=pathlib.Path(__file__).parent
for file in ['e_pow.c','s_scalbn.c']:
 s=(d/'upstream'/file).read_text()
 s=s.replace('i0 = ((*(int*)&one)>>29)^1; i1=1-i0;', 'i0 = i1 = 0;')
 for pattern,replacement in [
 (r'__HI\((\w+)\) \+= \(n<<20\)',r'SET_HI(\1, (uint32_t) HI(\1) + ((uint32_t) n << 20))'),
 (r'__([HL])O?I?\((\w+)\)\s*=(?!=)\s*([^;]+);',lambda m: f'SET_{"HI" if m[1]=="H" else "LO"}({m[2]}, {m[3]});'),
 ]:
  s=re.sub(pattern,replacement,s)
 s=s.replace('__HI(', 'HI(').replace('__LO(', 'LO(')
 s=s.replace('j += (n<<20);', 'j = (int32_t)((uint32_t)j + ((uint32_t)n << 20));').replace('(j-0xc090cc00)','((uint32_t)j-0xc090cc00U)')
 s=re.sub(r'\bscalbn\b','reference_scale',s).replace('__ieee754_pow','reference_pow')
 if file=='e_pow.c':
  if '--literal' not in __import__('sys').argv:
   s=s.replace('4.13813679705723846039e-08','0x1.6376972bea4d0p-25')
 (d/file).write_text(s)
