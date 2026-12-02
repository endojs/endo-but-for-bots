from pathlib import Path
import re

for file in ['e_pow.c','s_scalbn.c']:
 s=Path(file).read_text().replace('#include "fdlibm.h"',r'''#include "words.h"''')
 s=s.replace('int i0,i1,i,j,k,yisint,n;', 'int i,j,k,yisint,n;')
 s=re.sub(r'^\s*i0 = .*?i1=1-i0;','',s,flags=re.M)
 s=re.sub(r'__(HI|LO)\((\w+)\)\s*=([^;]*);',r'\2 = set_\1(\2, \3);',s)
 s=s.replace('j += (n<<20);','j = signed_word((uint32_t)j + ((uint32_t)n << 20));')
 s=s.replace('__HI(z) += (n<<20);','z = set_HI(z, (uint32_t)__HI(z) + ((uint32_t)n << 20));')
 s=s.replace('if((j>>20)<=0)', 'if(j < 0x00100000)')
 s=s.replace('__ieee754_pow','reference_pow').replace('scalbn','reference_scalbn')
 Path('patched_'+file).write_text(s)
