"""Replay every bundled program with the production Windows engine, including stock and independent STEP control points."""
import FreeCAD
import sys, time, math, traceback
from verify_axis516 import (PARTS, EXTRA as ORIGINAL, MODELS, STAGE, ROOT, OUT as PREV, VIEWS as OLD_VIEWS,
    read, png, frame, Replay, program_hash, json_save, digest)
from flow519 import FINISH
OUT=ROOT/'reports/axis519'
APP=ROOT/'build/AXIS-CNC-v5.19.0'
DLL=APP/'cnc_engine.dll'
ASSETS=APP/'data/flutter_assets/cad/advanced'
EXTRA=ORIGINAL|{'bowl':'偏心球窝'}
VIEWS=OLD_VIEWS|{'bowl':(.62,.83,1.36)}
KEYS=[*PARTS,*EXTRA]
def project(key):
    if key=='bowl':return OUT/'import/bowl/bowl.axis'
    return PREV/'projects'/(key+'.axis')
def folder(key):
    return MODELS/key if key in PARTS else (OUT if key=='bowl' else PREV)/'import'/key

def check(a,dll,key):
    t=time.monotonic()
    file=project(key)
    models=folder(key)
    stored=read(file)
    prior=read(PREV/(key+'.json')) if key!='bowl' else None
    if prior:
        assert digest(file)==prior['project']
        origin=dict(title=prior['source']['title'],left=prior['report']['solid']['residual_mm3'],
            code=prior['hash'],pitch=prior['setup']['pitch'])
    else:
        origin=dict(title=EXTRA[key],ball_finish=FINISH,pitch=stored['setup']['pitch'])
    if key in PARTS:
        j=a(op='workpiece',key=key,optimized=True)
        probes=read(ROOT/'reports/precision/step'/(key+'.json'))
    else:
        assert digest(ASSETS/'solid_cam.py')==digest(ROOT/'cad/advanced/solid_cam.py')
        assert digest(ASSETS/'validation'/file.name)==digest(file)
        j=a(op='load',**stored)
        probes=read((OUT if key=='bowl' else PREV)/'probes'/(key+'.json'))
    if prior:
        assert prior['step']['step']==probes['step']
        assert prior['hash']==program_hash(j)
    assert a.dll.cnc_data_count()==58
    assert stored['code']==j['code'] and stored['setup']==j['setup']
    assert stored['geometry']==a(op='geometry')
    assert digest(models/(key+'.stl'))==probes['mesh'] and digest(models/(key+'.step'))==probes['step']
    print(key,j['segments'],'replay',flush=True)
    v=a(op='inspect_all')
    assert v['alarm'] is None and abs(v['time']-j['total'])<.001 and not v['unavailable']
    z=v['solid']
    fine=v['refine']['solid']
    assert z['available'] and not z['deep'] and not fine['deep'] and not v['refine']['alarm']
    for s in (v['support'],v['refine']['support']):
        assert s['bodies']==1 and not s['loose'] and not s['unsupported']
    assert not v['transfer'] or v['transfer']['passed']
    for k in ('x','y'):
        r=v['lateral'][k]
        assert r['available'] and r['refined']['factor']==4
        if not r['refined']['passed']:assert not v['qualified']
    if key in ('seat','step','plate'):assert v['qualified']
    timeline=j['timeline']
    runs=timeline['runs']
    assert all(b[0]>=a[1]-1e-6 for a,b in zip(runs,runs[1:]))
    assert abs(sum(r[1]-r[0] for r in runs)-timeline['seconds'][2])<1e-5
    axis=v['rotary']
    assert timeline['joint_segments']==axis['simultaneous']
    assert 0<=axis['joint_removed_mm3']<=v['removed']+.00001
    info=dict(seconds=timeline['seconds'],count=len(runs),joint=timeline['joint_segments'],
        phases=timeline['phases'],longest=max(runs,key=lambda r:r[1]-r[0],default=None))
    if key in ('impeller','bowl'):
        assert axis['simultaneous']>10000 and axis['joint_removed_mm3']>0.
    raw=a(op='normal_probes',points=[row[1:] for row in probes['rows']])
    known=[v for v in raw if v is not None]
    lim=j['setup']['tolerance']
    step=dict(points=len(raw),measured=len(known),unresolved=len(raw)-len(known),
        omitted_faces=probes['unprobed_faces'],faces=probes['faces'],step=probes['step'],
        mesh=probes['mesh'],max_left=max(known+[0.]),max_over=-min(known+[0.]),
        high=sum(d>lim['left_mm'] for d in known),deep=sum(d< -lim['over_mm'] for d in known))
    if prior:
        info['step_changed']=sum(x!=y for x,y in zip(raw,prior['probes']))
        info['previous_pass']=prior['report']['qualified']
    if key=='bowl':
        info['sample']=sample(a,axis,runs)
    w,h=960,660
    pose=VIEWS[key]
    timings=[]
    for flag in (0,STAGE,2*STAGE,3*STAGE,4*STAGE):
        img,state,ms=frame(a,w,h,j['total'],32|flag,*pose)
        timings.append(round(ms,2))
    assert abs(state[16]-v['removed'])<.001
    png(OUT/(key+'.png'),w,h,img[:h].tobytes())
    report=dict(timeline=info,key=key,engine=digest(dll),source=origin,hash=program_hash(j),project=digest(file),
        lines=len(j['code'].splitlines()),tools=len(j['setup']['tools']),changes=len(j['changes']),
        setup=j['setup'],segments=j['segments'],total=j['total'],step=step,probes=raw,report=v,
        render_ms=timings,elapsed=time.monotonic()-t)
    json_save(OUT/(key+'.json'),report)
    print(key,v['qualified'],round(z['residual_mm3'],4),round(fine['residual_mm3'],4),
        [x['high'] for x in (z,v['lateral']['x'],v['lateral']['y'],v['adaptive'])],
        'step',step['high'],step['deep'],step['unresolved'],'seconds',round(report['elapsed'],1),flush=True)


def sample(a,axis,runs):
    peak=axis['peak']
    run=next(r for r in runs if r[4:6]==[3,1] and r[0]<=peak['start']+.00001 and r[1]>=peak['end']-.00001)
    pts=[]
    for i in range(9):
        t=run[0]+(run[1]-run[0])*i/8
        img,state,ms=frame(a,832,536,t,4|256,.48,.40,1.38)
        rates=list(a.dll.cnc_data(a.ptr)[48:58])
        assert all(math.isfinite(x) for x in rates)
        png(OUT/f'rotary-{i}.png',832,536,img[:536].tobytes())
        pts.append(dict(t=state[10],line=int(state[11]),xyzac=state[:5],removed=state[16],rates=rates,ms=ms))
    assert pts[-1]['removed']>pts[0]['removed']
    assert all(max(abs(p['rates'][k]) for p in pts)>0 for k in (3,4))
    return pts

if __name__=='__main__':
    errors=[]
    for key in sys.argv[1:] or KEYS:
        a=Replay(DLL)
        try:check(a,DLL,key)
        except Exception:
            traceback.print_exc()
            errors.append(key)
        finally:a.close()
    assert not errors,errors
