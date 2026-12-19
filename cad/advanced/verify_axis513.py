"""Replay the same rocker, measure image-space edge scatter and verify untouched material."""
import ctypes as ct
import sys
import time
import numpy as np
from plan_axis511 import program_hash
from verify_axis512 import ROOT, Replay, DLL as PREVIOUS, OUT as PRIOR, read, json_save, digest, png
from regress_axis512 import load, PARTS

OUT=ROOT/'reports/axis513'
APP=ROOT/'build/AXIS-CNC-v5.13.0'
DLL=APP/'cnc_engine.dll'
STAGE=1<<23
LIVE=1<<26

def frame(a,w,h,t,flags=533,yaw=.5,elevation=.73,zoom=1.):
    s=time.perf_counter()
    addr=a.render(a.ptr,w,h,t,yaw,elevation,zoom,flags)
    ms=1000*(time.perf_counter()-s)
    assert addr
    state=list(a.dll.cnc_data(a.ptr)[:48])
    assert state[22]==0
    pixels=np.ctypeslib.as_array((ct.c_ubyte*(w*(h+216)*4)).from_address(addr)).reshape(h+216,w,4)
    return pixels,state,ms

def compare_pose(ref,state):
    # Number of dirty tiles and timings are frame-specific.
    assert ref[:21]==state[:21] and ref[22:30]==state[22:30] and ref[32:]==state[32:]

def measure(img,side):
    # Windowed edge position from the local contrast on either side.
    # Transform the selected lines by the actual camera's projection.
    height,width=img.shape[:2]
    scale=height/648
    if side=='L':
        t=np.arange(round(width/2+(305-448)*scale),
                    round(width/2+(409-448)*scale))
        x=(t+.5-width/2)/scale+447.5
        y=x+42.-.023*(x-300)
        c=np.rint((y-323.5)*scale+height/2-.5).astype(int)
        sample=img[c[:,None]+np.arange(-6,7),t[:,None],:3].mean(axis=-1)
    else:
        t=np.arange(round(height/2+(320-324)*scale),round(height/2+(404-324)*scale))
        y=(t+.5-height/2)/scale+323.5
        x=536.-.097*(y-320)
        c=np.rint((x-447.5)*scale+width/2-.5).astype(int)
        sample=img[t[:,None],c[:,None]+np.arange(-6,7),:3].mean(axis=-1)
    high=sample[:,:4].mean(axis=1)
    low=sample[:,9:12].mean(axis=1)
    assert (high-low).min()>70
    mix=(sample-low[:,None])/(high-low)[:,None]
    pos=c-2.5+np.clip(mix[:,4:9],0,1).sum(axis=1)
    a,b=np.polyfit(t,pos,1)
    distances=(pos-a*t-b)/np.hypot(a,1.)
    return dict(rms=float(np.sqrt(np.mean(distances**2))),pv=float(np.ptp(distances)),
        contrast=float(np.median(high-low)),points=len(t))

def inspect(dll):
    record=dict(engine=digest(dll),baseline=digest(PREVIOUS),views={})
    for engine,prior in [(PREVIOUS,True),(dll,False)]:
        a=Replay(engine)
        try:
            j=a(op='workpiece',key='rocker')
            assert j['segments']==95183
            t=j['total']
            check=a(op='verify')
            assert not check['alarm']
            file=OUT/'rocker-check.stl'
            a(op='export',time=t,path=str(file))
            sha=digest(file)
            file.unlink()
            if prior:
                record.update(seconds=t,raw_sha=sha,removed=check['removed'],code=program_hash(j))
                solid=check['solid']
            else:
                assert (t,sha,check['removed'],program_hash(j),check['solid'])==(
                    record['seconds'],record['raw_sha'],record['removed'],record['code'],solid)
            for w,h,label in [(896,648,'normal'),(2752,1173,'wide')]:
                info=record['views'].setdefault(label,dict(width=w,height=h,results={}))['results']
                if prior:
                    modes=[('old',0)]
                else:
                    modes=[('plain',0),('live',LIVE)]+[(str(i),i*STAGE) for i in range(1,5)]
                for name,samples in modes:
                    pic,state,ms=frame(a,w,h,t,533|samples)
                    assert state[11]==61672 and abs(state[16]-check['removed'])<.0001
                    if samples==0:
                        ref=state
                    compare_pose(ref,state)
                    if name=='live': inset=pic[h:].copy()
                    if name.isdigit(): assert np.array_equal(inset,pic[h:])
                    vals=[measure(pic[:h],side) for side in 'LR']
                    info[name]=dict(edges=vals,ms=ms)
                    print(label,name,[round(v['rms'],5) for v in vals],round(ms,2),flush=True)
                    if name in ['old','plain','live','4'] and (label=='normal' or name in ('old','4')):
                        png(OUT/f'{label}-{name}.png',w,h,pic[:h].tobytes())
                if not prior:
                    for before,after in zip(info['old']['edges'],info['4']['edges']):
                        assert after['rms']<.7*before['rms'],(before,after)
                        assert after['contrast']>.93*before['contrast']
                    if label=='normal':
                        assert digest(OUT/'normal-old.png')==digest(OUT/'normal-plain.png')
                        for before,after in zip(info['old']['edges'],info['live']['edges']):
                            assert after['rms']<.82*before['rms']
        finally:a.close()
    json_save(OUT/'edges.json',record)

def check_cases(dll):
    prior=read(PRIOR/'cases.json')
    assert prior['engine']==digest(PREVIOUS)
    cases={}
    for key,camera in PARTS.items():
        a=Replay(dll)
        try:
            j=load(a,key)
            v=a(op='verify')
            ref=prior['cases'][key]
            assert program_hash(j)==ref['code']
            assert not v['alarm'] and abs(v['time']-j['total'])<.001
            assert v['solid']==read(ROOT/'reports/axis511/checked'/(key+'.json'))['base']['solid']
            assert v['support']==ref['support'] and abs(v['removed']-ref['removed'])<.0001
            for i,flag in enumerate((0,LIVE,STAGE,2*STAGE,3*STAGE,4*STAGE,0)):
                pic,state,ms=frame(a,896,648,j['total'],32|flag,*camera)
                assert abs(state[16]-v['removed'])<.0001
                if i==0:
                    pose=state
                    plain=pic[:648].copy()
                compare_pose(pose,state)
                if i==5: png(OUT/f'case-{key}.png',896,648,pic[:648].tobytes())
                if i==6: assert np.array_equal(plain,pic[:648])
            file=OUT/(key+'-check.stl')
            exported=a(op='export',path=str(file),time=j['total'])
            sha=digest(file)
            file.unlink()
            assert sha==ref['raw'] and not exported['surface'] and exported['triangles']==ref['triangles']
            cases[key]=dict(segments=j['segments'],code=program_hash(j),removed=v['removed'],
                            alarm=v['alarm'],support=v['support'],raw=sha,triangles=exported['triangles'],
                            same_solid=True,remaining=v['solid']['residual_mm3'])
            print(key,j['segments'],round(v['removed'],3),'raw STL matches',sha[:12],flush=True)
        finally:
            a.close()
    assert len(cases)==7
    json_save(OUT/'cases.json',dict(engine=digest(dll),baseline=digest(PREVIOUS),cases=cases))


def timing(dll):
    rows=[]
    reference={}
    for engine,mode,flag,w,h in [(PREVIOUS,'5.12',0,896,648),(dll,'plain',0,896,648),
                                (dll,'live',LIVE,896,648),(PREVIOUS,'5.12',0,2752,1174),
                                (dll,'wide',0,2752,1174)]:
        a=Replay(engine)
        try:
            job=load(a,'rocker')
            frames,dt=65,.04
            for t in (744.4,29458.67):
                assert t+dt*frames<job['total']
                times=[]
                cut=[]
                for i in range(-1,frames):
                    _,state,ms=frame(a,w,h,t+i*dt,532|flag,.31+i*.001,.51,1.42)
                    times.append(ms)
                    cut.append(state[16])
                assert cut[-1]>cut[0] and cut==reference.setdefault(t,cut)
                m,p=np.percentile(times[1:],[50,95])
                rows.append(dict(mode=mode,w=w,h=h,t=t,frames=frames,dt=dt,seek_ms=times[0],
                                 median_ms=float(m),p95_ms=float(p),cut_mm3=cut[-1]-cut[0]))
                print(w,mode,t,round(m,2),round(p,2),round(cut[-1]-cut[0],5),flush=True)
        finally:
            a.close()
    json_save(OUT/'performance.json',dict(engine=digest(dll),baseline=digest(PREVIOUS),frames=rows))


if __name__=='__main__':
    OUT.mkdir(parents=True,exist_ok=True)
    tasks={'edges':inspect,'cases':check_cases,'timing':timing}
    for k in sys.argv[1:] or list(tasks): tasks[k](DLL)
