"""Exercise native frame generation during cuts, resize and reversible M6 handoff."""
import FreeCAD
import numpy as np
from verify_axis515 import OUT, PROJECTS, DLL, Replay, read, program_hash, digest, json_save, frame, STAGE
from verify_axis513 import LIVE, compare_pose


def same_machine(ref, state):
    # Viewport changes affect yaw, elevation, screen coordinates, projection
    # and render timings. Keep all machine, process and material quantities.
    differences=[(i,ref[i],state[i]) for i in [*range(5),*range(9,21),*range(22,30)]
                 if ref[i]!=state[i]]
    assert not differences, differences


def check(key):
    a=Replay(DLL)
    try:
        j=a(op='load',**read(PROJECTS/(key+'.axis')))
        code=program_hash(j)
        # Start near an actual cut. Select only intervals containing fresh chips.
        t=744.4 if key=='rocker' else 24.
        stats=[]
        for w,h,flags in [(896,648,32|LIVE),(1920,1080,32),(2752,1174,32),(896,648,32|LIVE)]:
            _,pose,first=frame(a,w,h,t,flags)
            if stats:same_machine(prev,pose)
            for attempt in range(80):
                _,pose,_=frame(a,w,h,t,flags)
                start=pose[16]
                _,pose,_=frame(a,w,h,t+1.,flags)
                t+=1.
                if pose[16]>start:break
            elapsed=[]
            start=pose[16]
            for i in range(1,97):
                _,prev,ms=frame(a,w,h,t+i*.04,flags,.4+i*.001,.64,1.15)
                elapsed.append(ms)
            t+=96*.04
            median,p95=np.percentile(elapsed,[50,95])
            removed=prev[16]-start
            print(key,w,h,'resize/median/p95 ms',round(first,2),round(median,2),
                  round(p95,2),'cut',round(removed,5),flush=True)
            assert removed>0
            stats.append(dict(w=w,h=h,live=bool(flags&LIVE),time_end=t,frames=len(elapsed),
                         first_ms=first,median_ms=median,p95_ms=p95,maximum_ms=max(elapsed),cut_mm3=removed))
        # Revisit identical handoff poses in non-sequential order and change
        # viewport without advancing program time or changing material.
        change=j['changes'][0]
        times=[change['start'],*change['edges'],change['end']]
        states=[]
        for u in times:
            _,pose,_=frame(a,896,648,u,32)
            states.append(pose)
        for i in (10,6,4,1,0,8,5,7,2,3,9,10):
            _,pose,_=frame(a,1920,1080,times[i],32)
            same_machine(states[i],pose)
            last=pose
        for stage in range(1,5):
            _,pose,_=frame(a,1920,1080,times[10],32|stage*STAGE)
            compare_pose(last,pose)
        assert len(set(s[16] for s in states))==1
        return dict(program=code,windows=stats,m6_line=change['line'],m6_checks=12,still_checks=4)
    finally:
        a.close()


if __name__=='__main__':
    result=dict(engine=digest(DLL),cases={})
    for key in ['rocker','rose','impeller']:
        result['cases'][key]=check(key)
    json_save(OUT/'resize.json',result)
