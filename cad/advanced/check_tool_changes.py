"""Sample live FFI transforms across actual M6 cycles. No machine connection."""
import math
import sys
from pathlib import Path
from verify_axis59 import OUT, DLL, Replay, PARTS, digest, json_save


def inspect(axis,job):
    events=job['changes']
    ids=[t['id'] for t in job['setup']['tools']]
    lengths=[t['length'] for t in job['setup']['tools']]
    slots=job['magazine']
    tools=sorted(ids[i] for i in slots)
    assert events and len(slots)<=8 and len(set(slots))==len(slots)
    checks=[]
    for c in events:
        edges=c['edges']
        old,new=ids[c['old']],ids[c['new']]
        a,b=c['from'],c['to']
        assert old!=new and (slots[a],slots[b])==(c['old'],c['new'])
        start=c['start']
        read=lambda t:axis(op='tool_station',time=t)
        initial=read(start)
        assert not initial['alarm'] and initial['spindle']==old,initial
        removed=initial['removed']
        max_error=0.
        samples=0
        min_height=1e9
        times=[start]+edges+[c['end']]
        for stage,(lo,hi) in enumerate(zip(times,times[1:])):
            for n in range(12):
                t=lo+(n+.5)/12*(hi-lo)
                state=read(t)
                assert not state['alarm'] and abs(t-state['time'])<1e-6
                assert not state['coolant'] and state['removed']==removed
                assert state['line']==c['line']
                if stage>0:assert state['rpm']==0.
                mounted=state['spindle']
                assert mounted==(old if stage<=3 else None if stage<=7 else new)
                assert sorted(v for v in [*state['pockets'],mounted] if v is not None)==tools
                if stage in range(3,8):
                    assert state['slide']==1
                if stage in range(1,9):
                    assert abs(state['gauge'][0]+112.)<.001
                    assert 217.999<=state['gauge'][2]<=230.001
                if stage==5:
                    assert state['tcp'] is None and abs(state['gauge'][2]-230)<.0001
                if stage in (3,4,6,7):
                    seat=state['seats'][a if stage<5 else b]
                    max_error=max(max_error,math.dist(seat,[-112.,0.,218.]))
                    assert math.dist(state['gauge'][:2],seat[:2])<.001
                for slot,tool in enumerate(state['pockets']):
                    if tool is not None:
                        min_height=min(min_height,state['seats'][slot][2]-lengths[slots[slot]])
                samples+=1
        assert max_error<.001
        assert min_height>job['setup']['height']+10
        closed=read(c['end']-1e-7)
        assert closed['spindle']==new and closed['removed']==removed
        assert math.dist(initial['tcp'],closed['tcp'])<.001
        t=(edges[4]+edges[5])/2
        turning=read(t)
        assert read(start)==initial
        assert read(t)==turning and read(c['end']-1e-7)==closed
        checks.append(dict(line=c['line'],start=start,end=c['end'],seconds=c['end']-start,
            old=old,new=new,source=a+1,target=b+1,removed_before=removed,removed_after=closed['removed'],
            tcp_return_mm=math.dist(initial['tcp'],closed['tcp']),seat_offset_mm=max_error,
            lowest_parked_tip_mm=min_height,samples=samples,rewind=True,edges=edges))
    return checks


def run(dll,keys):
    axis=Replay(dll)
    try:
        for key in keys:
            job=axis(op='example',id=21) if key=='cam' else axis(op='workpiece',key=key)
            checks=inspect(axis,job)
            end=axis(op='verify')
            assert not end['alarm'] and end['time']>=job['total']-.00001
            print(key,len(checks),sum(x['samples'] for x in checks),'points',max(x['seat_offset_mm'] for x in checks),flush=True)
            json_save(OUT/'cycles'/(key+'.json'),dict(engine=digest(dll),key=key,changes=checks,
                seconds=end['time'],removed=end['removed'],tools=job['setup']['tools'],slots=job['magazine']))
    finally:
        axis.close()


if __name__=='__main__':
    (OUT/'cycles').mkdir(exist_ok=True,parents=True)
    run(DLL,sys.argv[1:] or ['cam',*PARTS])
