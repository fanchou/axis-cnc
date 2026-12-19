"""Independent sampled clearance along the postprocessed T8 root and flank paths."""
import FreeCAD
import re
import numpy as np
from verify_axis521 import OUT,folder,DLL,Replay,project,read,json_save,program_hash,digest
def segments(code):
    prefix,tail=code.split('(BLADE ROOT FINISH)')
    assert tail.strip().startswith('T8 M6')
    current=None
    for line,text in enumerate(tail.splitlines(),prefix.count('\n')+1):
        words=dict(re.findall(r'([XYZACG])([+\-.0-9]+)',text))
        if 'G' not in words:continue
        if words['G']=='0' and 'X' not in words:continue
        if 'Z' not in words:continue
        p=np.array([float(words.get(k,0)) for k in 'XYZAC'])
        if words['G']=='1':
            assert current is not None and 'X' in words and 'Y' in words
            yield line,current,p
        else:assert words['G']=='0'
        current=p

def run():
    a=Replay(DLL)
    try:
        j=read(project('impeller'))
        tool=next(t for t in j['setup']['tools'] if t['id']==8)
        assert tool['ball']
        b=a(op='load',**j)
        r=tool['diameter']/2
        lines,start,end=map(np.asarray,zip(*segments(j['code'])))
        t=np.arange(0,1.001,.25)[None,:,None]
        q=(start[:,None,:]*(1-t)+end[:,None,:]*t).reshape(-1,5)
        A,C=np.radians(q[:,3:]).T
        axes=np.c_[np.sin(A)*np.sin(C),np.sin(A)*np.cos(C),np.cos(A)]
        rays=np.c_[q[:,:3]+axes*r,axes]
        hits=[]
        for i in range(0,len(q),80000):
            hits.extend(a(op='ball_contacts',radius=r,rays=rays[i:i+80000].tolist()))
        d=np.array(hits,dtype=float)
        i=np.nanargmax(d)
        info=dict(engine=digest(DLL),program=program_hash(b),radius=r,blocks=len(lines),samples=len(d),
            no_intersection=int(np.isnan(d).sum()),intrusions=int((d>1.e-6).sum()),max_shift_mm=float(d[i]),
            line=int(lines[i//5]),fraction=(i%5)/4,xyzac=q[i].tolist())
        print(info)
        json_save(OUT/'contact-check.json',info)
        assert info['intrusions']==0
    finally:a.close()
if __name__=='__main__':run()
