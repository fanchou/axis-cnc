"""Production DLL against 5.15. Same models, probes, tolerances and grid pitch."""
import FreeCAD
import time, sys
from verify_axis515 import (PARTS,EXTRA,MODELS,POSE,STAGE,ROOT,OUT as PREV,read,
    png,frame,Replay,program_hash,json_save,digest)
from check_finish516 import OUT,PARTS as CHANGED,improved
import verify_hotspots515 as hot

DLL=ROOT/'build/AXIS-CNC-v5.16.0/cnc_engine.dll'
PROJECTS=OUT/'projects'
ASSETS=DLL.parent/'data/flutter_assets/cad/advanced'
# Allow enough room below the work origin for the full height of deep blanks.
VIEWS=PARTS|POSE|{'yoke':(1.09,.45,1.13),'barrel':(.68,.35,1.18),
                  'impeller':(.35,.69,1.34),'step':(.53,.62,1.29),
                  'seat':(.53,.62,1.38),'saddle':(.84,.54,1.27) }


def check(a,dll,key):
    t=time.monotonic()
    file=PROJECTS/(key+'.axis')
    prior=read(PREV/(key+'.json'))
    original=PREV/'projects'/file.name
    assert digest(original)==prior['project']
    stored=read(file)
    assert stored['geometry']==read(original)['geometry']
    assert dict(stored['setup'],tools=prior['setup']['tools'])==prior['setup']
    if key not in CHANGED:assert digest(file)==prior['project']
    origin=dict(prior['source'],left=prior['report']['solid']['residual_mm3'],
        code=prior['hash'],pitch=prior['setup']['pitch'])
    if key in PARTS:
        j=a(op='workpiece',key=key,optimized=True)
        assert j['optimized']==(key not in ('plate','rose'))
        origin['proposal']=dict(stages=[])
        if key=='impeller':
            for stage in ('extra','second'):
                proposal=read(OUT/('impeller-'+stage+'.json'))
                origin['proposal']['stages'].extend(proposal['stages'])
            assert len(origin['proposal']['stages'])==12
        probes=read(ROOT/'reports/precision/step'/(key+'.json'))
        models=MODELS/key
    else:
        assert digest(ASSETS/'solid_cam.py')==origin['cam']
        assert digest(ASSETS/'validation'/file.name)==digest(file)
        j=a(op='load',**stored)
        probes=read(OUT/'probes'/(key+'.json'))
        models=OUT/'import'/key
    assert prior['step']['step']==probes['step']
    assert (program_hash(j)!=prior['hash'])==(key in CHANGED)
    assert stored['code']==j['code'] and stored['setup']==j['setup']
    assert stored['geometry']==a(op='geometry')
    assert digest(models/(key+'.stl'))==probes['mesh'] and digest(models/(key+'.step'))==probes['step']
    print(key,j['segments'],'replay',flush=True)
    v=a(op='inspect_all')
    assert v['alarm'] is None and abs(v['time']-j['total'])<.001 and not v['unavailable']
    z=v['solid']
    fine=v['refine']['solid']
    assert z['available'] and not z['deep'] and not fine['deep'] and not v['refine']['alarm']
    if key not in CHANGED:
        assert dict(v['lateral'],ms=0)==dict(prior['report']['lateral'],ms=0)
        for group in ('solid','adaptive','normal'):
            assert v[group]==prior['report'][group],(key,group)
        assert fine==prior['report']['refine']['solid']
    for s in (v['support'],v['refine']['support']):
        assert s['bodies']==1 and not s['loose'] and not s['unsupported']
    assert not v['transfer'] or v['transfer']['passed']
    for k in ('x','y'):
        assert v['lateral'][k]['deep']==(prior['report']['lateral'][k]['deep'] if key=='rose' else 0)
    assert v['adaptive']['deep']==0
    if key in ('seat','step','plate'):assert v['qualified']
    if key=='saddle':assert v['rotary']['moving']>1000
    if key=='impeller':assert v['rotary']['simultaneous']>10000
    if key=='seat':assert len(v['bores']['features'])>=10
    raw=a(op='normal_probes',points=[row[1:] for row in probes['rows']])
    known=[v for v in raw if v is not None]
    lim=j['setup']['tolerance']
    step=dict(points=len(raw),measured=len(known),unresolved=len(raw)-len(known),
        omitted_faces=probes['unprobed_faces'],faces=probes['faces'],step=probes['step'],
        mesh=probes['mesh'],max_left=max(known+[0.]),max_over=-min(known+[0.]),
        high=sum(d>lim['left_mm'] for d in known),deep=sum(d< -lim['over_mm'] for d in known))
    if key in CHANGED:improved(key,v,raw)
    else:assert raw==prior['probes'] and step==prior['step']
    w,h=960,660
    pose=VIEWS[key]
    timings=[]
    for flag in (0,STAGE,2*STAGE,3*STAGE,4*STAGE):
        img,state,ms=frame(a,w,h,j['total'],32|flag,*pose)
        timings.append(round(ms,2))
    assert abs(state[16]-v['removed'])<.001
    png(OUT/(key+'.png'),w,h,img[:h].tobytes())
    report=dict(key=key,engine=digest(dll),source=origin,hash=program_hash(j),project=digest(file),
        lines=len(j['code'].splitlines()),tools=len(j['setup']['tools']),changes=len(j['changes']),
        setup=j['setup'],segments=j['segments'],total=j['total'],step=step,probes=raw,report=v,
        render_ms=timings,elapsed=time.monotonic()-t)
    json_save(OUT/(key+'.json'),report)
    print(key,v['qualified'],round(z['residual_mm3'],4),round(fine['residual_mm3'],4),
        [x['high'] for x in (z,v['lateral']['x'],v['lateral']['y'],v['adaptive'])],
        'step',step['high'],step['deep'],step['unresolved'],'seconds',round(report['elapsed'],1),flush=True)

    if key not in ('step','seat','plate'):
        hot.OUT,hot.PROJECTS,hot.DLL=OUT,PROJECTS,dll
        result=hot.inspect(key,report['engine'],active=a)
        json_save(OUT/(key+'-local.json'),result)


if __name__=='__main__':
    errors=[]
    for key in sys.argv[1:] or [*PARTS,*EXTRA]:
        a=Replay(DLL)
        try:check(a,DLL,key)
        except Exception:
            import traceback
            traceback.print_exc()
            errors.append(key)
        finally:a.close()
    assert not errors,errors
