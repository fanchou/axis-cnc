"""Collect both XZ interval sets after complete replays, using the matching engines."""
import FreeCAD
from verify_axis522 import ROOT,OUT,PREV,DLL,Replay,read,program_hash,digest,json_save,project
from verify_axis521 import DLL as OLD,project as prior
import sys

def collect(label):
    path,engine,ref=(project('impeller'),DLL,OUT) if label=='after' else (prior('impeller'),OLD,PREV)
    a=Replay(engine)
    try:
        j=a(op='load',**read(path))
        v=a(op='verify')
        assert not v['alarm'] and not v['solid']['deep']
        rows=[]
        for i in range(294,325,2):
            s=a(op='section',plane='xz',index=i)
            assert s['pitch']==.25 and s['origin']==-73.
            cells=s['columns'][332:420]
            assert all(not c[2] for c in cells)
            rows.append(dict(y=s['position'],cells=cells))
        record=dict(sha=digest(engine),hash=program_hash(j),rows=rows,residual=v['solid']['residual_mm3'])
        json_save(OUT/('hub-'+label+'.json'),record)
        print(label,record['hash'],record['residual'])
    finally:a.close()
if __name__=='__main__':collect(sys.argv[1])
