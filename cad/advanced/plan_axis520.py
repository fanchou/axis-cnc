"""Generate CAM variants, keeping AXIS 5.19 CAD, blank, alignment and tolerances fixed."""
import FreeCAD
from pathlib import Path
import sys, time, math, json, shutil, traceback
import numpy as np
import shapely as sh
from verify_axis519 import (Replay, DLL as BASE, ROOT, OUT as PREV, program_hash, read,
    json_save, digest, project as original, folder, KEYS, PARTS)
from solid_cam import Shadow, mesh, fingerprint
from flow519 import FINISH
from plan_axis516 import write

OUT=ROOT/'reports/axis520'
WORK=ROOT/'build/axis520'
PROJECTS=OUT/'projects'
PATCH=ROOT/'cad/advanced/process520'
CURVED=('saddle','bowl')
FIXED=('step','seat','plate')
# Candidate tool pockets / reachable depth. Contact curves are derived from the
# cumulative stock-side silhouette, never traced through a hidden shoulder.
LEVELS={
 'rocker':([(6,4.)],[(4,12.),(4,14.),(4,16.),(4,28.)]),
 'gear':([(8,3.),(8,13.07)],[(8,8.),(8,12.),(8,13.07)]),
 'barrel':([(2,3.),(2,5.),(2,9.),(2,36.6)],[(2,5.),(2,10.),(2,12.),(2,18.),(2,36.6),(5,64.)]),
 'yoke':([(1,12.)],[(7,48.),(7,67.),(7,73.)]),
 'impeller':([],[(8,32.)]),
}

def source(key):
    return read(original(key))

def front_back(j,rear,front):
    base=j['code']
    assert base.count('AXIS_FLIP_X')==1 and base.endswith('M30\n')
    return dict(j,code=base[:-4].replace('AXIS_FLIP_X',rear+'AXIS_FLIP_X')+front+'M30\n')

def patch(k,j):
    old=source(k)
    a,b=old['code'][:-4].split('AXIS_FLIP_X')
    c,d=j['code'][:-4].split('AXIS_FLIP_X')
    assert c.startswith(a) and d.startswith(b)
    edits=[]
    if len(c)>len(a):edits.append([len(a),len(a),c[len(a):]])
    if len(d)>len(b):edits.append([len(old['code'])-4,len(old['code'])-4,d[len(b):]])
    assert old['code'].isascii() and j['code'].isascii()
    return dict(source=fingerprint(old['code'].encode()),edits=edits,tools=j['setup']['tools'])

def perimeters(k,job,levels=None,margin=.00032,delta=0.,sample=.00012):
    s=job['setup']
    if k=='impeller' and len(s['tools'])==7:
        s['tools'].append(dict(s['tools'][1],id=8,diameter=2.8,flute=34.,length=41.,holder=18.,teeth=2))
    tri,_=mesh(folder(k)/(k+'.stl'))
    d=s['height']
    programs=[]
    for reverse,sequence in zip((True,False),levels if levels is not None else LEVELS[k]):
        oriented=tri*[1,-1,-1]-[0,0,d] if reverse else tri
        if np.einsum('ij,ij->i',oriented[:,0],np.cross(oriented[:,1],oriented[:,2])).sum()<0:
            oriented=oriented[:,::-1]
        roofs=Shadow(oriented)
        last=0
        post=[]
        for tool,depth in sequence:
            t=next(t for t in s['tools'] if t['id']==tool)
            r=t['diameter']*.5
            assert not t['ball'] and t['profile']=='standard' and depth<=t['flute']
            level=depth-delta
            silhouette=roofs.at(level,.00002)
            res=math.ceil(math.pi/math.sqrt(16*margin/r))
            offset=silhouette.buffer(r+margin,quad_segs=res)
            loops=sh.get_parts(sh.line_merge(offset.boundary))
            for curve in sorted(loops,key=lambda c:-c.length):
                if curve.length<.05:continue
                coords=list(curve.simplify(sample,preserve_topology=False).coords)
                if len(coords)<3:continue
                if last!=tool:
                    if last:post+=['G0 Z25','M9','M5','G0 X0 Y0']
                    last=tool
                    post+=['(CAD WALL FINISH '+('B' if reverse else 'A')+')',
                        'G90 G21 G17 G94','G0 Z25','G0 A0 C0',f'T{tool} M6','S8200 M3','M8']
                x,y=coords[0]
                post+=[f'G0 X{x:.6f} Y{y:.6f}',f'G1 Z{-level:.6f} F{32 if r<1. else 70}']
                feed=85 if r<1. else (165 if r<2 else 235)
                for i,(x,y) in enumerate(coords[1:]):
                    post.append(f'G1 X{x:.6f} Y{y:.6f}'+(f' F{feed}' if not i else ''))
                post+=['G0 Z5']
        if last:post+=['G0 Z25','M9','M5','G0 X0 Y0','']
        programs.append('\n'.join(post))
    return front_back(job,*programs)

def curved(k,a):
    j=source(k)
    old=j['code'].partition('(BALL SURFACE')[0]+'M30\n'
    j['setup']['tools'].pop()
    opts=FINISH if k=='bowl' else dict(diameter=4.,step=.2,tilt=22.,precision=True)
    r=a(op='solid_cam',path=str(folder(k)/(k+'.stl')),setup=j['setup'],code=old,
        ball_finish=dict(opts,polish=True))
    assert a(op='geometry')==j['geometry']
    return dict(setup=r['setup'],code=r['code'],geometry=j['geometry'])

def evaluate(k,j,a,label='trial',blocked=None):
    s=time.monotonic()
    old=read(PREV/(k+'.json'))
    v0=old['report']
    print(k,label,'NC',len(j['code']),flush=True)
    result=a(op='load',**j)
    print(k,result['segments'],'segments',round(result['total'],2),flush=True)
    v=a(op='verify')
    if v['alarm']:
        if blocked is not None:blocked[label]=v['alarm']
        line=v['alarm'].get('line',0)
        print(k,'alarm',v['alarm'],j['code'].splitlines()[line-2:line+1],flush=True)
        return
    if v['support']['loose'] or v['support']['unsupported'] or v['support']['bodies']!=1:
        if blocked is not None:blocked[label]=dict(reason='装夹支撑不完整',support=v['support'])
        print(k,label,'unstable support',flush=True)
        return
    z=v['solid']
    gain=v0['solid']['residual_mm3']-z['residual_mm3']
    diff=z['missing_mm3']-v0['solid']['missing_mm3']
    probes=read(ROOT/'reports/precision/step'/(k+'.json')) if k in PARTS else None
    rows=a(op='normal_probes',points=[p[1:] for p in probes['rows']]) if probes else []
    known=[p for p in rows if p is not None]
    note=dict(key=k,hash=program_hash(result),segments=result['segments'],total=result['total'],gain=gain,extra_missing=diff,
        high=z['high'],deep=z['deep'],normal=v['normal'],residual=z['residual_mm3'],max_over=z['max_over'],
        max_step=max(known+[0.]),over_step=-min(known+[0.]),step_high=sum(p>j['setup']['tolerance']['left_mm'] for p in known),
        step_unresolved=len(rows)-len(known),elapsed=time.monotonic()-s)
    j['setup']=result['setup']
    write(WORK/f'{k}-{label}.axis',j)
    json_save(WORK/f'{k}-{label}.json',note)
    print(k,{a:round(b,6) if type(b)==float else b for a,b in note.items() if a not in ('hash','key','normal')},flush=True)
    return note

if __name__=='__main__':
    for key in sys.argv[1:]:
        engine=Replay(BASE)
        try:
            j=perimeters(key,source(key))
            evaluate(key,j,engine)
        except Exception:traceback.print_exc()
        finally:engine.close()
