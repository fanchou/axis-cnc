"""A/C replay snapshots, same-time invariance across sizes, backwards M6, and actual joint cutting."""
import FreeCAD
import numpy as np
from verify_axis520 import OUT, DLL, Replay, read, program_hash, digest, json_save, frame, project
from verify_resize515 import same_machine

def check():
    a=Replay(DLL)
    try:
        j=a(op='load',**read(project('bowl')))
        ref=read(OUT/'bowl.json')
        assert ref['engine']==digest(DLL) and ref['hash']==program_hash(j)
        gauges=read(OUT/'bowl-radial.json')
        first,last=gauges['run'][:2]
        assert a.dll.cnc_data_count()==58
        def render(w,h,t,near):
            mode=64 if near else 256
            _,s,ms=frame(a,w,h,t,4|mode,.48,.43 if near else .4,1.32 if near else 1.38)
            v=list(a.dll.cnc_data(a.ptr)[48:58])
            assert np.all(np.isfinite(v)) and not s[22]
            return s,v,ms
        def compare(x,y):
            same_machine(x[0],y[0])
            assert x[1]==y[1]
        checkpoints=[first+i*(last-first)/8 for i in range(9)]
        keys=[render(896,648,t,False) for t in checkpoints]
        assert keys[-1][0][16]>keys[0][0][16]
        assert all(max(abs(k[1][i]) for k in keys)>0 for i in (3,4,8,9))
        windows=[]
        for w,h,near in ((896,648,False),(1920,1080,True),(2752,1174,False),(896,648,True)):
            init=render(w,h,first,near)
            compare(keys[0],init)
            times=[]
            for i in range(1,65):
                state=render(w,h,first+i*(last-first)/64,near)
                if i%8==0:compare(keys[i//8],state)
                times.append(state[2])
            median,p95=np.percentile(times,[50,95])
            result=dict(w=w,h=h,near=near,frames=len(times),seek_and_resize_ms=init[2],
                median_ms=median,p95_ms=p95,max_ms=max(times),cut_mm3=state[0][16]-init[0][16])
            windows.append(result)
            print(result,flush=True)
        for i in (8,4,0,7,3,6,5,1,2,8):
            compare(keys[i],render(1920,1080,checkpoints[i],True))
        change=j['changes'][-1]
        moments=[change['start'],*change['edges'],change['end']]
        handoff=[render(896,648,t,False) for t in moments]
        assert len({f[0][16] for f in handoff})==1
        for i in (10,6,4,1,0,8,5,7,2,3,9,10):
            compare(handoff[i],render(1920,1080,moments[i],False))
        json_save(OUT/'resize.json',dict(engine=digest(DLL),hash=ref['hash'],windows=windows,
            reverse_checks=10,tool_change_line=change['line'],m6_checks=12))
    finally:a.close()

if __name__=='__main__':check()
