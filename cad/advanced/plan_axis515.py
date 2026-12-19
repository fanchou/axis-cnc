"""Generate checked, editable multi-setup proposals from unchanged catalog jobs."""
import sys,json,time
from pathlib import Path
from plan_axis511 import CUTS,program_hash
from verify_precision import Replay,ROOT,PARTS,json_save,digest
from rest_cam import Operations

OUT=ROOT/'reports/axis515'
PROJECTS=OUT/'projects'
DLL=ROOT/'build/AXIS-CNC-v5.15.0/cnc_engine.dll'
# Separate from the generic import planner. Indexed levels for the already
# roughed catalogue fixtures. Use one end mill for both faces where possible.
CONTOURS={
    'rocker':(3.,[.25,.5,.75,1,2,3,4],[]),
    'gear':(1.6,[1,2,2.5,3],[1,8,11,12,14,18,22,26]),
    'yoke':(5.,[],[5,10,15,20,25,31,40,50,58,63,67,70,73]),
    'barrel':(5.,[1,3,6,9],[1,5,6.5,9,10,12,18,30,42,54,63,64]),
}

def finish_long_arm(job):
    # STEP rocker face 15. Exterior R19 tangent to two straight sides.
    # Keep both arc ends inside that face. Stop 0.5 mm above the fixture.
    from math import sin,cos,atan2
    cutter=job['setup']['tools'][3]
    assert cutter['id']==4 and cutter['diameter']==4. and cutter['flute']>=27.5
    x,y=-19.500171,34.999485
    start=atan2(.7716417052,.6360574493)+.003
    end=atan2(.5422677832,-.8402057196)-.003
    r=19.+cutter['diameter']/2+.004
    dx,dy=cos(start)*r,sin(start)*r
    return '\n'.join(['(LONG ARM CURVED WALL FINISH)','T4 M6','M3 S7200','M8','G0 Z3',
        f'G0 X{x+dx:.6f} Y{y+dy:.6f}','G1 Z-27.50000 F75',
        f'G3 X{x+r*cos(end):.6f} Y{y+r*sin(end):.6f} I{-dx:.6f} J{-dy:.6f} F240',
        'G0 Z25','M9','M5','G0 X0 Y0','M30',''])

def contour(job,key):
    if key not in CONTOURS:return
    diameter,rear,front=CONTOURS[key]
    tools=job['setup']['tools']
    aft,top=job['code'].split('AXIS_FLIP_X')
    if key=='gear':
        # The 1.6 mm web mill only covers 0.7 mm of a 1 mm flank.
        # A 2.12 mm 90-degree mill leaves 0.04 mm radial clearance to
        # the straight wall. Its cutting length covers the 12 mm terrace.
        assert tools[5]['id']==6 and tools[5]['profile']=='v'
        tools[5].update(diameter=2.12,flute=13.)
    chosen=next((t['id'] for t in tools if t['diameter']==diameter and
                 t['flute']>=max(rear+front)+.5 and not t.get('ball') and
                 t.get('profile','standard')=='standard'),None)
    for levels,reverse in ((front,False),(rear,True)):
        if not levels:continue
        ops=Operations(job)
        ops.contours(key,diameter,levels,back=reverse)
        if not chosen:chosen=tools[-1]['id']
        else:tools.pop()
        ops.lines[1]=f'T{chosen} M6'
        lines='\n'.join(ops.lines+['G0 X0 Y0',''])
        if reverse:aft+=lines
        else:top=top.rstrip()[:-3]+lines+'M30\n'
    if key=='rocker':
        # Three reversed 45-degree bore entrances from the STEP drawing.
        # Reuse T5. Its 0.1 mm flat radius is part of the centre offset.
        passes=['(REVERSE BORE CHAMFERS)','T5 M6','M3 S7200','M8','G0 Z3']
        for x,y,inside in [(-55.500171,30.000515,14.),(62.499829,30.000515,7.),(-19.500171,-34.999485,9.)]:
            r=inside-.116
            passes.extend([f'G0 X{x+r:.6f} Y{y:.6f}','G1 Z-1.000000 F60',
                f'G3 X{x+r:.6f} Y{y:.6f} I{-r:.6f} J0 F215','G0 Z3'])
        aft+='\n'.join(passes+['G0 Z25','M9','M5','G0 X0 Y0',''])
        top=top.rstrip()[:-3]+finish_long_arm(job)
    job['code']=aft+'AXIS_FLIP_X'+top

def make(a,dll,key):
    start=time.monotonic()
    log=lambda *s:print(key,round(time.monotonic()-start,1),*s,flush=True)
    j=a(op='workpiece',key=key)
    original=program_hash(j)
    geom=a(op='geometry')
    ref=json.loads((ROOT/'reports/axis514/axis-check.json').read_bytes())['cases'][key]
    assert ref['code']==original
    info=dict(original=original,engine=digest(dll))
    if key in CONTOURS:
        contour(j,key)
        j=a(op='load',setup=j['setup'],code=j['code'],retain=True,keep_target=True)
    v=a(op='verify')
    solid=v['solid']
    log('contour',v['alarm'],solid.get('residual_mm3'),solid.get('deep'),j['segments'],len(j['setup']['tools']))
    assert not v['alarm'] and solid['deep']==0 and solid['residual_mm3']<=ref['z']['residual_mm3']
    info['contour']=dict(code=program_hash(j),left=solid['residual_mm3'])
    if key in CUTS:
        opt=dict(zip('diameter flute length holder step depth angle c'.split(),CUTS[key]),feed=380,rpm=8200)
        info['options']=opt
        try:
            p=a(op='rest_auto',**opt)
        except ValueError as e:
            info['reason']=str(e)
            log('skipped',str(e))
        else:
            assert p['before']==solid and p['gain']>0 and p['checks']['adaptive']['deep']==0
            info['stages']=p['stages']
            info['trials']=p['trials']
            info['fine_left']=p['fine']['after']['residual_mm3']
            log('stages',len(p['stages']),p['gain'],p['after']['residual_mm3'],info['fine_left'])
            j=a(op='load',setup=p['setup'],code=p['code'],retain=True,keep_target=True)
            assert a(op='verify')['solid']==p['after']
    if key in CUTS and original!=program_hash(j):
        from solid_cam import fingerprint,ROOT as MODELS
        base=json.loads((MODELS/key/'cam.json').read_bytes())
        rear,front=base['code'].split('AXIS_FLIP_X')
        front=front.rstrip()[:-3]
        newrear,newfront=j['code'].split('AXIS_FLIP_X')
        assert newrear.startswith(rear) and newfront.startswith(front)
        out=MODELS.parent/'process'
        out.mkdir(exist_ok=True)
        # Only store the extra movements. The immutable base NC and CAD
        # remain separate and are checked again when loading this option.
        delta=dict(source=fingerprint(base['code'].encode()),back=newrear[len(rear):],
             tail=newfront[len(front):],tools=j['setup']['tools'][len(base['setup']['tools']):])
        if key=='gear':delta['replacement']=j['setup']['tools'][5]
        (out/(key+'.json')).write_text(json.dumps(delta,separators=(',',':')),encoding='utf8')
    path=PROJECTS/(key+'.axis')
    path.write_text(json.dumps(dict(setup=j['setup'],code=j['code'],geometry=geom),
        separators=(',',':'),ensure_ascii=False),encoding='utf8')
    info.update(code=program_hash(j),segments=j['segments'],file=digest(path),elapsed=time.monotonic()-start)
    json_save(OUT/(key+'-plan.json'),info)
    log('saved',j['segments'])

if __name__=='__main__':
    PROJECTS.mkdir(exist_ok=True,parents=True)
    dll=Path(sys.argv[1]).resolve() if len(sys.argv)>1 else DLL
    for key in sys.argv[2:] or PARTS:
        a=Replay(dll)
        try:make(a,dll,key)
        finally:a.close()
