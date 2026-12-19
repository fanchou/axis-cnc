"""Exercise the last M6 of each changed NC in the full machine view."""
import FreeCAD
from itertools import groupby
from verify_axis516 import DLL,PROJECTS,digest,OUT,Replay,program_hash,read,json_save,frame


def check(key):
    a=Replay(DLL)
    try:
        ref=read(OUT/(key+'.json'))
        j=a(op='load',**read(PROJECTS/(key+'.axis')))
        assert program_hash(j)==ref['hash'] and digest(DLL)==ref['engine']
        change=j['changes'][-1]
        edges=[change['start'],*change['edges'],change['end']]
        times=[(lo+hi)*.5 for lo,hi in zip(edges,edges[1:])]
        poses=[]
        for i,t in enumerate(times):
            w,h=(896,648) if i%2==0 else (1920,1080)
            _,state,_=frame(a,w,h,t,5)
            assert abs(state[10]-t)<.001
            poses.append(state)
        tools=[int(p[12]) for p in poses]
        print(key,change['line'],change['old'],change['new'],tools,flush=True)
        assert [x for x,g in groupby(tools)]==[change['old'],-1,change['new']]
        assert all(p[13]==p[18]==p[19]==0 and p[16]==poses[0][16] for p in poses)
        return dict(program=ref['hash'],line=change['line'],times=times,removed=poses[0][16],
                    spindle=[None if t<0 else j['setup']['tools'][t]['id'] for t in tools])
    finally:a.close()


if __name__=='__main__':
    record=dict(engine=digest(DLL),cases={})
    for k in ['gear','yoke','barrel','impeller']:
        record['cases'][k]=check(k)
        json_save(OUT/'handoffs.json',record)
