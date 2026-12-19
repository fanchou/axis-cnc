"""Replay the desktop NC and compare terminal stock with independent STEP probes."""
import FreeCAD
import sys, subprocess, json, time, shutil, tempfile
from pathlib import Path
from verify_precision import PARTS, MODELS
from verify_axis513 import read, png, STAGE, frame
from plan_axis515 import ROOT,OUT,PROJECTS,DLL,Replay,program_hash,json_save,digest
from test_process_cam import coupon
import step_probes

EXTRA={'step':'双面交叉槽','seat':'多级沉孔座','saddle':'圆弧导向槽'}
POSE={'step':(.53,.62,1.5),'seat':(.53,.62,1.5),'saddle':(.84,.54,1.55)}
BASE=ROOT/'reports/axis514/axis-check.json'

def imported(a,key):
    cam=DLL.parent/'data/flutter_assets/cad/advanced/solid_cam.py'
    src=Path(__file__).with_name('solid_cam.py')
    if not cam.exists():cam=src
    assert digest(cam)==digest(src)
    folder=OUT/'import'/key
    folder.mkdir(exist_ok=True,parents=True)
    model=folder/(key+'.step')
    coupon(key).exportStep(str(model))
    def apply(*args):
        subprocess.run([sys.executable,'-I','-B',str(cam.resolve()),'--out',str(folder),*args],check=True)
    apply('--fit',str(model))
    fit=read(folder/'fit.json')
    params=fit['strategy']
    def make(args,**extra):
        apply(*args)
        plan=read(folder/'cam.json')
        assert plan['sha256']==fit['sha256']==digest(folder/'model.stl')
        return a(op='solid_cam',setup=plan['setup'],code=plan['code'],path=str(folder/'model.stl'),**extra)
    original=make(['--generate','6','2','0','.25'])
    baseline=a(op='verify')
    assert not baseline['alarm']
    opts=dict(ball_finish=dict(diameter=4,step=.2,tilt=22,precision=True)) if params['curved'] else {}
    args=['--precision','--generate',*(str(params[k]) for k in ('diameter','step','rear','pitch')),
          '--finish',str(params['finish'])]
    j=make(args,**opts)
    p=PROJECTS/(key+'.axis')
    p.write_text(json.dumps(dict(setup=j['setup'],code=j['code'],geometry=a(op='geometry')),
        separators=(',',':'),ensure_ascii=False),encoding='utf8')
    shutil.copyfile(folder/'model.stl',folder/(key+'.stl'))
    step_probes.MODELS=OUT/'import'
    step_probes.OUT=OUT/'probes'
    step_probes.sample(key)
    (folder/'cam.json').unlink()
    return j,dict(title=EXTRA[key],strategy=params,code=program_hash(original),pitch=.25,
      left=baseline['solid']['residual_mm3'],cam=digest(src))

def check(a,dll,key):
    t=time.monotonic()
    file=PROJECTS/(key+'.axis')
    if key in PARTS:
        j=a(op='workpiece',key=key,optimized=True)
        earlier=read(BASE)['cases'][key]
        p=read(OUT/(key+'-plan.json'))
        assert p['original']==earlier['code']
        assert p['code']==program_hash(j) and p['file']==digest(file)
        assert j['optimized']==(key not in ('plate','rose'))
        origin=dict(title=j['part']['title'],left=earlier['z']['residual_mm3'],code=p['original'],
            pitch=earlier['pitch'],proposal=p)
        probes=read(ROOT/'reports/precision/step'/(key+'.json'))
        models=MODELS/key
    else:
        j,origin=imported(a,key)
        probes=read(OUT/'probes'/(key+'.json'))
        models=OUT/'import'/key
    # Require the editable project to be the exact program, setup and CAD
    # that the library/automatic import path selected, not just a screenshot.
    stored=read(file)
    assert stored['code']==j['code'] and stored['setup']==j['setup']
    assert stored['geometry']==a(op='geometry')
    assert digest(models/(key+'.stl'))==probes['mesh'] and digest(models/(key+'.step'))==probes['step']
    print(key,j['segments'],'replay',flush=True)
    v=a(op='inspect_all')
    assert v['alarm'] is None and abs(v['time']-j['total'])<.001 and not v['unavailable']
    z=v['solid']
    fine=v['refine']['solid']
    assert z['available'] and not z['deep'] and not fine['deep'] and not v['refine']['alarm']
    assert z['residual_mm3']<=origin['left']+.00001
    if key not in ('plate','rose'):assert z['residual_mm3']<origin['left']
    for s in (v['support'],v['refine']['support']):
        assert s['bodies']==1 and not s['loose'] and not s['unsupported']
    assert not v['transfer'] or v['transfer']['passed']
    for k in ('x','y'):
        assert v['lateral'][k]['deep']==(earlier[k]['deep'] if key=='rose' else 0)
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
    w,h=960,660
    pose=(PARTS|POSE)[key]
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

if __name__=='__main__':
    PROJECTS.mkdir(exist_ok=True,parents=True)
    dll=Path(sys.argv[1]).resolve() if len(sys.argv)>1 else DLL
    errors=[]
    for key in sys.argv[2:] or [*PARTS,*EXTRA]:
        a=Replay(dll)
        try:check(a,dll,key)
        except Exception:
            import traceback
            traceback.print_exc()
            errors.append(key)
        finally:a.close()
    assert not errors,errors
