"""Plan ball-centre passes on the STEP root of a nine-pair impeller."""
import FreeCAD
import Part, sys, time
import numpy as np
from verify_axis520 import ROOT,OUT as PREV,project as old,folder,Replay,read,digest,program_hash,json_save
from verify_axis521 import DLL as ENGINE
from plan_axis516 import write
from plan_axis520 import perimeters
from blade_cam import blade_faces,emit
from finish516 import start,finish,prepend
from rest_cam import Operations
WORK=ROOT/'build/axis521'
KEY='impeller'
MODEL=folder(KEY)
PREVIOUS=read(PREV/'impeller.json')

def reference(a,j):
    assert digest(MODEL/'impeller.step')==PREVIOUS['step']['step']
    assert digest(MODEL/'impeller.stl')==PREVIOUS['step']['mesh']
    a(op='reference',path=str(MODEL/'impeller.stl'),setup=j['setup'],code='G0 Z5\nM30')
    return list(blade_faces(Part.read(str(MODEL/'impeller.step'))))

def base(diameter):
    j=read(old(KEY))
    if diameter==2.7:return j,4
    # Reallocate the last pocket; the existing T5 has sufficient flute to
    # contour the deck. Recompute its offset with T5's actual diameter.
    j['setup']['tools'].pop()
    j['code']=j['code'].split('(CAD WALL FINISH A)')[0]+'M30\n'
    j=perimeters(KEY,j,([],[(5,32.)]))
    assert len(j['setup']['tools'])==8 and j['setup']['tools'][-1]['id']==8
    j['setup']['tools'][-1]=dict(j['setup']['tools'][3],id=8,diameter=diameter,flute=36.,length=41.,holder=18.)
    return j,8

def root_rows(pair,r,count,front=True):
    v=np.linspace(0,1,count)
    for face,sign in [(pair[0],1),(pair[1],-1)]:
        if not front and sign<0:continue
        def evaluate(u):
            p=np.array([list(face.valueAt(k,s)) for k,s in zip(u,v)])-[0,0,39]
            n=np.array([list(face.normalAt(k,s)) for k,s in zip(u,v)])
            return p+n*(r+.016),n
        lo=1. if sign>0 else 4.
        height=evaluate(np.full(count,lo+sign))[0][:,2]-evaluate(np.full(count,lo))[0][:,2]
        u=lo+sign*(r+.7)/height
        floor=-32+r+.009
        for _ in range(5):
            xyz,n=evaluate(u)
            u+=sign*(floor-xyz[:,2])/height
        xyz,n=evaluate(u)
        xyz[:,2]=floor
        side=n[:,:2]/np.linalg.norm(n[:,:2],axis=1,keepdims=True)
        lean=np.maximum(0.,-n[:,2:]/np.linalg.norm(n[:,:2],axis=1,keepdims=True)+.024)
        axis=np.c_[lean*side,np.ones(count)]
        axis/=np.linalg.norm(axis,axis=1,keepdims=True)
        for delta in ([1.9,1.12,.63,.27,0.] if sign>0 else [.66,.3,0.]):
            centers=xyz.copy()
            centers[:,:2]+=side*delta
            yield centers,axis

def clear_routes(a,rows,r,pad=.004,max_raise=.05):
    rows=list(rows)
    rays=np.vstack([np.c_[center,axis] for center,axis in rows])
    hits=[]
    for i in range(0,len(rays),50000):
        hits.extend(a(op='ball_contacts',radius=r+pad,rays=rays[i:i+50000].tolist()))
    shift=np.array(hits,dtype=float)
    start=0
    for center,axis in rows:
        hit=shift[start:start+len(center)]
        mask=np.isfinite(hit)&(hit<max_raise)
        xyz=center+axis*(np.nan_to_num(hit).clip(0,None)-r)[:,None]
        angles=np.c_[np.degrees(np.arccos(axis[:,2])),np.degrees(np.unwrap(np.arctan2(axis[:,0],axis[:,1])))]
        poses=np.c_[xyz,angles]
        def approach(k):
            return np.r_[xyz[k]+axis[k]*(6.-xyz[k,2])/axis[k,2],angles[k]]
        for lo,hi in np.flatnonzero(np.diff(np.r_[False,mask,False])).reshape(-1,2):
            if hi-lo>=3:yield np.vstack([approach(lo),poses[lo:hi],approach(hi-1)])
        start+=len(center)

def add(j,paths,tool,title):
    ops=Operations(j)
    ops.lines=start(title,tool,10500)
    emit(ops,paths,True)
    finish(ops.lines)
    # Long entries and axial departures. Feed will be limited per measured
    # segment before a candidate can be installed.
    for i,line in enumerate(ops.lines):
        if line.startswith('G1 '):
            if ' F110' in line:ops.lines[i]=line.replace(' F110',' F600')
            elif ' F400' in line:ops.lines[i]=line.replace(' F400',' F240')
            elif ops.lines[i+1].startswith('G0 '):ops.lines[i]=line+' F1200'
    return prepend(j,'\n'.join(ops.lines))

def inner_rows(pair,r,tilt=15.,bearing=82.,step=.33):
    # Restricted span of the long main vane, from the leading edge past
    # the hub shoulder. The loft parameters follow the STEP surface.
    v=np.linspace(0,.119,24)
    face=pair[0]
    t,b=np.radians([tilt,bearing])
    axis=np.array([np.sin(t)*np.cos(b),np.sin(t)*np.sin(b),np.cos(t)])
    for u in np.linspace(1.91,1.061,int(27/step)+1):
        p=np.array([list(face.valueAt(u,s)) for s in v])-[0,0,39]
        n=np.array([list(face.normalAt(u,s)) for s in v])
        yield p+n*(r+.014),np.tile(axis,(len(v),1))

def plan(a,diameter,mode):
    j,tool=base(diameter)
    pairs=reference(a,j)
    r=diameter/2
    rows=[row for pair,count in zip(pairs,[201,154]) for row in root_rows(pair,r,count)]
    paths=list(clear_routes(a,rows,r,pad=.010))
    if 'inner' in mode:
        opts=(15.,82.,.33) if not mode.endswith('b') else (18.,77.,.3)
        flank=list(clear_routes(a,inner_rows(pairs[0],r,*opts),r,pad=.009,max_raise=.035))
        print('inner',len(flank),sum(map(len,flank))*9,flush=True)
        paths.extend(flank)
    if mode.startswith('hub'):
        from hub521 import plan_hub
        paths.extend(plan_hub(a,r,mode='hub_guard' if 'guard' in mode else mode))
    print('roots',len(paths),sum(map(len,paths))*9,flush=True)
    return add(j,paths,tool,'BLADE ROOT FINISH')

def replay(a,j,label):
    stem=WORK/label
    print(label,'code',len(j['code']),len(j['code'].splitlines()),flush=True)
    write(stem.with_suffix('.axis'),j)
    b=a(op='load',**j)
    print('NC moves',b['segments'],'joint',b['timeline']['joint_segments'],'minutes',round(b['total']/60,2),flush=True)
    j['setup']=b['setup']
    assert a(op='geometry')==j['geometry']
    write(stem.with_suffix('.axis'),j)
    v=a(op='verify')
    if v['alarm']:
        i=v['alarm']['line']
        print('alarm',v['alarm'],j['code'].splitlines()[i-2:i+1],flush=True)
        return
    probe=read(ROOT/'reports/precision/step/impeller.json')
    raw=a(op='normal_probes',points=[row[1:] for row in probe['rows']])
    known=[x for x in raw if x is not None]
    tol=j['setup']['tolerance']
    summary=dict(hash=program_hash(b),segments=b['segments'],total=b['total'],probes=raw,report=v,
        high=sum(y>tol['left_mm'] for y in known),deep=sum(y< -tol['over_mm'] for y in known),unknown=len(raw)-len(known))
    json_save(stem.with_suffix('.json'),summary)
    print(label,'z',*[v['solid'][k] for k in ('residual_mm3','missing_mm3','high','deep')],
        'normal',v['normal']['high'],v['normal']['deep'],'step',summary['high'],summary['deep'],summary['unknown'],
        'flex',v['process']['flex_tool'],v['process']['flex_um'],flush=True)
    feed=a(op='feed_plan',limit_um=48.)
    j['code']=feed.pop('code')
    feed.pop('setup')
    print('feed',feed,len(j['code']),flush=True)
    write(WORK/(label+'-feed.axis'),j)
    json_save(WORK/(label+'-feed.json'),feed)
    return summary
if __name__=='__main__':
    WORK.mkdir(exist_ok=True,parents=True)
    if len(sys.argv)!=4 or not sys.argv[3].isalnum():
        raise SystemExit('impeller521.py diameter mode label')
    a=Replay(ENGINE)
    try:
        if replay(a,plan(a,float(sys.argv[1]),sys.argv[2]),sys.argv[3]) is None:
            raise SystemExit('候选报警，禁止应用')
    finally:a.close()
