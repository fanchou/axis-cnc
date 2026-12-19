"""Integrate the actual post-replay excess intervals by radius, both releases."""
import FreeCAD
from verify_axis522 import PREV, OUT, ROOT, DLL, Replay, read, json_save, project, program_hash, digest
from verify_axis521 import DLL as OLD_DLL,project as old
import numpy as np

def measure(dll,path,report):
    if report:assert digest(dll)==report['engine']
    a=Replay(dll)
    try:
        j=a(op='load',**read(path))
        if report:assert program_hash(j)==report['hash']
        v=a(op='verify')
        if report:assert v['solid']==report['report']['solid']
        dx,dy=v['solid']['step']
        nx=round(j['setup']['width']/dx)
        ny=round(j['setup']['depth']/dy)
        assert nx*ny==v['solid']['columns']
        cloud=[]
        for i in range(ny):
            row=a(op='section',plane='xz',index=i)
            assert row['pitch']==dx and len(row['columns'])==nx
            for ix,(_,gaps,missing) in enumerate(row['columns']):
                x=row['origin']+(ix+.5)*dx
                for lo,hi in gaps:
                    cloud.append((x,row['position'],lo,hi))
        return np.array(cloud),v,program_hash(j)
    finally:a.close()

def divide(points,v,edges):
    x,y,lo,hi=points.T
    dx,dy=v['solid']['step']
    vol=(hi-lo)*dx*dy
    assert abs(vol.sum()-v['solid']['residual_mm3'])<.00001
    r=np.hypot(x,y)
    by_ring=np.histogram(r,edges,weights=vol)[0]
    floor=abs(lo+32.)<.0001
    deck=np.histogram(r[floor],edges,weights=vol[floor])[0]
    assert abs(by_ring.sum()-vol.sum())<.00001
    return dict(rings=by_ring.tolist(),deck=deck.tolist(),floor_mm3=float(deck.sum()),intervals=len(points))

def main():
    edges=[0,15,19,25,35,45,55,65,73]
    result=dict(edges=edges)
    for key,dll,file,ref in [('before',OLD_DLL,old('impeller'),PREV),('after',DLL,project('impeller'),OUT)]:
        report=read(ref/'impeller.json') if (ref/'impeller.json').exists() else None
        cloud,v,code=measure(dll,file,report)
        result[key]=dict(divide(cloud,v,edges),program=code,engine=digest(dll))
        print(key,result[key],flush=True)
    json_save(OUT/'zones.json',result)
if __name__=='__main__':main()
