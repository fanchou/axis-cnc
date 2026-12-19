"""Replay every bundled program with the production Windows engine, including stock and independent STEP control points."""
import FreeCAD
import sys, time, math, traceback
from verify_axis521 import (PARTS, EXTRA, STAGE, ROOT, OUT as PREV, VIEWS, KEYS,
    read, png, frame, Replay, program_hash, json_save, digest, project as baseline, folder)
from flow519 import FINISH
OUT=ROOT/'reports/axis522'
APP=ROOT/'build/AXIS-CNC-v5.22.0'
DLL=APP/'cnc_engine.dll'
ASSETS=APP/'data/flutter_assets/cad/advanced'

def project(key):
    return OUT/'projects'/(key+'.axis')

def check(a,dll,key):
    t=time.monotonic()
    file=project(key)
    models=folder(key)
    stored=read(file)
    prior=read(PREV/(key+'.json'))
    source=read(baseline(key))
    assert digest(baseline(key))==prior['project']
    assert source['geometry']==stored['geometry']
    assert stored['setup']==source['setup']
    if key=='impeller': assert stored['code'].startswith(source['code'][:-4])
    origin=dict(title=prior['source']['title'],left=prior['report']['solid']['residual_mm3'],
        code=prior['hash'],pitch=prior['setup']['pitch'],total=prior['total'],
        missing=prior['report']['solid']['missing_mm3'],qualified=prior['report']['qualified'])
    if key in PARTS:
        j=a(op='workpiece',key=key,optimized=key!='plate')
        probes=read(ROOT/'reports/precision/step'/(key+'.json'))
    else:
        assert digest(ASSETS/'solid_cam.py')==digest(ROOT/'cad/advanced/solid_cam.py')
        assert digest(ASSETS/'validation'/file.name)==digest(file)
        j=a(op='load',**stored)
        probes=read(models.parents[1]/'probes'/(key+'.json'))
    assert prior['step']['step']==probes['step']
    changed=key=='impeller'
    assert (prior['hash']!=program_hash(j))==changed
    assert a.dll.cnc_data_count()==58
    assert stored['code']==j['code'] and stored['setup']==j['setup']
    assert stored['geometry']==a(op='geometry')
    assert digest(models/(key+'.stl'))==probes['mesh'] and digest(models/(key+'.step'))==probes['step']
    print(key,j['segments'],'replay',flush=True)
    v=a(op='inspect_all')
    if v['alarm'] or v['unavailable'] or v['refine']['alarm']:
        print(key,v['alarm'],v['unavailable'],v['refine']['alarm'],flush=True)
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
        assert len(raw)==len(prior['probes'])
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

    audit_record(report)

def check_selection(stages):
    # The native JSON decoder and CPython may round one binary digit
    # differently when reading a decimal. This comparison is restricted to
    # embedded tool-selection metadata, never a machining tolerance.
    def equal(a,b):
        if isinstance(a,dict):return a.keys()==b.keys() and all(equal(a[k],b[k]) for k in a)
        if isinstance(a,list):return len(a)==len(b) and all(equal(x,y) for x,y in zip(a,b))
        if type(a)==type(b)==float:return abs(a-b)<=math.ulp(b)
        return type(a)==type(b) and a==b
    assert equal(stages,read(OUT/'selection.json')['stages'])

def audit_record(report):
    key=report['key']
    v=report['report']
    origin=report['source']
    z=v['solid']
    fine=v['refine']['solid']
    raw=report['probes']
    step=report['step']
    prior=read(PREV/(key+'.json'))
    changed=key=='impeller'
    for section,band in [(z,v['surface_band'])]+[(r,r['surface_band']) for r in (v['lateral']['x'],v['lateral']['y'])]:
        assert [section['high'],section['deep']]==band['rays']
        for i,n in enumerate(band['rays']):
            assert sum(band[k][i] for k in ('inside','outside','unresolved'))==n
    assert v['qualified'] or key not in ('saddle','bowl','plate','seat','step')
    if not changed:
        assert raw==prior['probes'] and prior['report']['solid']==z
        assert v['qualified']==prior['report']['qualified']
        assert prior['report']['refine']['solid']==fine
        for k in 'xy':assert v['lateral'][k]==prior['report']['lateral'][k]
    else:
        assert z['residual_mm3']<1104 and z['missing_mm3']==0
        assert fine['residual_mm3']<prior['report']['refine']['solid']['residual_mm3']
        assert v['process']['flex_um']<48.
        route=v['routing']
        check_selection(route['stages'])
        assert route['sweep']['passed'] and route['sweep']['blocked']==0
        assert route['joint_cuts']>0 and route['joint_removed']>0.
        assert route['peak']['mm3']>0
        assert abs(route['removed']+z['residual_mm3']-origin['left'])<1.e-5
        assert fine['missing_mm3']<=prior['report']['refine']['solid']['missing_mm3']+1e-7
        assert step['high']<=3 and not step['deep'] and not step['unresolved']
        assert all(v['lateral'][axis]['residual_mm3']<prior['report']['lateral'][axis]['residual_mm3'] for axis in 'xy')
        assert not v['qualified']
        for i,stage in enumerate(route['stages']):
            best=next(x for x in stage['options'] if x['tool']==stage['selected'])
            assert best['sweep']['passed'] and max(best['flex_um'])<=48. and not best['reject']
        assert step['high']<prior['step']['high'] and step['unresolved']<prior['step']['unresolved']
    assert z['residual_mm3']<=origin['left']+1e-6
    assert z['missing_mm3']<=origin['missing']+1e-6
    assert all(step[k]<=prior['step'][k] for k in ('high','deep','unresolved'))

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
