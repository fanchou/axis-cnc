"""Replay the final program, then inspect a real A+C engagement and its stock."""
import FreeCAD,math
import numpy as np
from verify_axis522 import OUT,PREV,DLL,Replay,project,digest,read,program_hash,json_save,frame,png,ROOT
from zones522 import divide

def replay():
    a=Replay(DLL)
    try:
        j=a(op='load',**read(project('impeller')))
        code=program_hash(j)
        v=a(op='verify')
        route=v['routing']
        assert v['alarm'] is None and route['sweep']['passed'] and len(route['stages'])==4
        assert route['joint_removed']>0 and route['joint_cuts']>0
        print('sweep',route['sweep'],'simultaneous',route['joint_cuts'],route['joint_removed'],flush=True)
        probes=read(ROOT/'reports/precision/step/impeller.json')
        raw=a(op='normal_probes',points=[row[1:] for row in probes['rows']])
        print('STEP',[(i+1,x) for i,x in enumerate(raw) if x is None or x>.05 or x<-.02],flush=True)
        print('normal',v['normal'],flush=True)
        meta=dict(hash=code,sha=digest(DLL),residual=v['solid']['residual_mm3'])
        cloud=[]
        rows=[]
        for i in range(584):
            q=a(op='section',plane='xz',index=i)
            assert q['pitch']==.25 and q['origin']==-73.
            for k,(_,gaps,holes) in enumerate(q['columns']):
                assert not holes
                for lo,hi in gaps:cloud.append((-73.+(k+.5)*.25,q['position'],lo,hi))
            if i in range(294,325,2):
                rows.append(dict(y=q['position'],cells=q['columns'][332:420]))
        json_save(OUT/'hub-after.json',dict(meta,rows=rows))
        base=read(PREV/'zones.json')
        zones=dict(edges=base['edges'],before=base['after'],
            after=dict(divide(np.array(cloud),v,base['edges']),program=code,engine=digest(DLL)))
        json_save(OUT/'zones.json',zones)
        print('rings',zones['after'],flush=True)
        peak=route['peak']
        run=next(r for r in j['timeline']['runs'] if r[4:6]==[3,1] and r[0]<=peak['start'] and r[1]>=peak['end'])
        print('peak',peak,run,flush=True)
        samples=[]
        for i in range(9):
            t=run[0]+(run[1]-run[0])*i/8
            img,s,ms=frame(a,832,536,t,4|256,.48,.40,1.38)
            rates=list(a.dll.cnc_data(a.ptr)[48:58])
            assert all(math.isfinite(x) for x in rates)
            png(OUT/f'joint-{i}.png',832,536,img[:536].tobytes())
            samples.append(dict(t=s[10],line=int(s[11]),xyzac=s[:5],removed=s[16],rates=rates,ms=ms))
            img,near,_=frame(a,832,536,t,4|64,-2.6,1.35,3.4)
            assert near[:5]==s[:5] and near[16]==s[16]
            png(OUT/f'tip-{i}.png',832,536,img[:536].tobytes())
        assert samples[-1]['removed']>samples[0]['removed']
        assert all(max(abs(p['rates'][k]) for p in samples)>0 for k in (3,4))
        json_save(OUT/'engagement.json',dict(meta,run=run,frames=samples,peak=peak))
        print('measured',samples[-1]['removed']-samples[0]['removed'])
    finally:a.close()
if __name__=='__main__':replay()
