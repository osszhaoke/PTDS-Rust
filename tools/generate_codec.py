"""Materialize the fixed GB18030 mapping from CPython. No runtime interpreter dependency."""
from pathlib import Path
import hashlib,json,struct,sys
root=Path.cwd()
def cp(b):
    try:return ord(b.decode('gb18030','strict'))
    except UnicodeDecodeError:return 0
two=bytearray()
for a in range(0x81,0xff):
    for b in [*range(0x40,0x7f),*range(0x80,0xff)]:two.extend(struct.pack('<I',cp(bytes([a,b]))))
ranges=[];i=0
for a in range(0x81,0xff):
    for b in range(0x30,0x3a):
        for c in range(0x81,0xff):
            for d in range(0x30,0x3a):
                point=cp(bytes([a,b,c,d]))
                if point:
                    if ranges and ranges[-1][0]+ranges[-1][2]==i and ranges[-1][1]+ranges[-1][2]==point:ranges[-1][2]+=1
                    else:ranges.append([i,point,1])
                i+=1
four=b''.join(struct.pack('<III',*row) for row in ranges)
for name,data in [('two-byte',two),('ranges',four)]:
    p=root/'resources'/('gb18030-'+name+'-v1.bin');p.write_bytes(data);print(name,len(data),hashlib.sha256(data).hexdigest())
print(sys.version, 'ranges',len(ranges))
