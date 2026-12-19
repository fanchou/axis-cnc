"""Full replay of the seven CAD examples. Does not alter a running GUI.
Run step_probes.py first, then this file once per build, e.g.
  verify_precision.py build/AXIS-CNC-v5.7.0/cnc_engine.dll after
"""
import sys,hashlib,json,time,ctypes as ct
from pathlib import Path
from verify_workpieces import Replay,digest,json_save,ROOT,MODELS,png
import numpy as np

PARTS={'yoke':(1.09,.37,1.38),'barrel':(.68,.32,1.37),'impeller':(.35,.67,1.2),
       'gear':(.35,.76,1.19),'rocker':(.41,.78,1.19),'plate':(.32,.89,1.23),'rose':(.35,.90,1.44)}
OUT=ROOT/'reports/precision'
def summary(axis,key,dll,tag,*,output=OUT,comparison=None,loaded=None):
    out=output/tag
    out.mkdir(parents=True,exist_ok=True)
    job=axis(op='workpiece',key=key) if loaded is None else loaded
    timing=time.perf_counter()
    v=axis(op='verify')
    run=time.perf_counter()-timing
    assert v['alarm'] is None and abs(v['time']-job['total'])<.001
    s=v['solid']
    assert s['available'] and not s['deep'],(key,s.get('deep'))
    old=tag=='before'
    def render(name,flags,camera):
        w,h=1024,704
        addr=axis.render(axis.ptr,w,h,job['total'],*camera,flags)
        assert addr
        data=axis.dll.cnc_data(axis.ptr)
        assert data[22]==0 and abs(data[16]-v['removed'])<.001
        png(out/(key+name+'.png'),w,h,ct.string_at(addr,w*h*4))
    render('',32,PARTS[key])
    if not old:
        render('-cad',1<<19,PARTS[key])
        render('-raw',32|(1<<22),PARTS[key])
    cached=out/(key+'.json')
    if old and cached.exists():
        saved=json.loads(cached.read_bytes())
        assert saved['sha']==digest(dll) and saved['base']['solid']==s
        print(key,'baseline confirmed',flush=True)
        return
    record=dict(sha=digest(dll),engine=dll.name,key=key,segments=job['segments'],setup=job['setup'],
        code_hash=hashlib.sha256(job['code'].encode()).hexdigest(),base=v)
    if not old:
        access=s['access']
        assert abs(sum(v for k,v in access.items() if k.endswith('_mm3'))-s['residual_mm3'])<.0005
        prior=json.loads(((comparison or OUT/'before')/(key+'.json')).read_bytes())
        if comparison is not None:
            assert s['step']==prior['base']['solid']['step']
            assert job['setup']['tolerance']==prior['setup']['tolerance']
            assert s['residual_mm3']<=prior['base']['solid']['residual_mm3']+.005
        elif key not in ('plate','rose'):
            assert s['residual_mm3']<prior['base']['solid']['residual_mm3']
        # Independent B-rep measurements in the final part frame.
        probes=json.loads((OUT/'step'/(key+'.json')).read_bytes())
        assert probes['step']==digest(MODELS/key/(key+'.step'))
        assert probes['mesh']==digest(MODELS/key/(key+'.stl'))
        deviations=axis(op='normal_probes',points=[p[1:] for p in probes['rows']])
        assert len(deviations)==len(probes['rows'])
        known=[d for d in deviations if d is not None]
        limits=job['setup']['tolerance']
        record['cad_samples']=dict(faces=probes['faces'],missed=probes['unprobed_faces'],
              step=probes['step'],mesh=probes['mesh'],values=deviations,measured=len(known),
              unresolved=len(deviations)-len(known),excess=sum(d>limits['left_mm'] for d in known),
              short=sum(d< -limits['over_mm'] for d in known),
              max_left=max(known+[0.]),max_over=-min(known+[0.]))
        # Read the physical material file back. Integrate the triangles
        # without using stored normals or any CAD-surface data.
        target=out/(key+'.stl')
        result=axis(op='export',time=job['total'],path=str(target))
        count=result['triangles']
        assert 84+50*count==target.stat().st_size
        mm=np.memmap(target,mode='r',offset=84,dtype=[('n','<3f'),('p','<9f'),('a','<u2')])
        vol=0.
        for i in range(0,count,100000):
            tri=mm['p'][i:i+100000].reshape(-1,3,3).astype(np.float64)
            vol+=np.einsum('ij,ij->i',tri[:,0],np.cross(tri[:,1],tri[:,2])).sum()/6
        del mm
        record['export']=dict(file=target.name,sha256=digest(target),triangles=count,volume=vol,delta=vol-s['stock_mm3'])
        assert abs(vol-s['stock_mm3'])<1.,record['export']
        for x,y,z in {'yoke':[(41,0,-31),(-41,0,-31)],'barrel':[(45,0,-31.53)]}.get(key,[]):
            point=axis(op='probe',x=x,y=y,time=job['total'])
            assert all(not (lo<z<hi) for lo,hi in point['intervals']),point
            record.setdefault('feature_points',[]).append(point)
        print(key,'base',round(s['coverage_pct'],5),'STEP',len(known),record['cad_samples']['short'],'export',round(vol-s['stock_mm3'],5),flush=True)
    timing=time.perf_counter()
    fine=axis(op='refine')
    record.update(seconds=[run,time.perf_counter()-timing],fine=fine)
    json_save(cached,record)
    for q in [v,fine]:
        assert not q['alarm'] and q['support']['bodies']==1 and not q['support']['loose'] and not q['support']['unsupported'],(key,q['alarm'],q['support'])
        if not old:assert q['solid']['deep']==0 and q['solid']['passed']==(key in ('plate','rose')),(key,q['solid']['deep'])
    print(key,'fine',round(fine['solid']['coverage_pct'],5),round(fine['solid']['residual_mm3'],3),[round(x,2) for x in record['seconds']],flush=True)
    return record

def main():
    dll=Path(sys.argv[1]).resolve()
    tag=sys.argv[2]
    assert tag in ('before','after')
    a=Replay(dll)
    try:
        for key in sys.argv[3:] or PARTS:summary(a,key,dll,tag)
    finally:a.close()

if __name__=='__main__':main()
