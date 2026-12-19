"""Repeat the same measured rocker sections, including rewind, with the release FFI."""
import ctypes as ct
import sys
import time
from pathlib import Path
import numpy as np
from plan_axis511 import ROOT, OUT as BASE, Replay, read, digest, json_save
from verify_workpieces import MODELS, png

OUT=ROOT/'reports/axis512'
APP=ROOT/'build/AXIS-CNC-v5.12.0'
DLL=APP/'cnc_engine.dll'
LIVE=402*60+3.49

def mesh(path):
    return np.memmap(path,mode='r',offset=84,dtype=[('n','<3f'),('p','<9f'),('a','<u2')])['p'].reshape(-1,3,3)

def section(t,z):
    t=t[(t[:,:,2].min(axis=1)<z)&(t[:,:,2].max(axis=1)>z)].astype(float)
    u=[]
    for j in range(3):
        a,b=t[:,j],t[:,(j+1)%3]
        mask=(a[:,2]>z)!=(b[:,2]>z)
        a,b=a[mask],b[mask]
        u.append(a[:,:2]+(b-a)[:,:2]*((z-a[:,2])/(b-a)[:,2])[:,None])
    return np.unique(np.round(np.vstack(u),9),axis=0)

def features(t):
    cad=mesh(MODELS/'rocker/rocker.stl')
    origin=(cad.min((0,1)).astype(float)+cad.max((0,1)))/2
    center=np.array([-57.,-28.])-origin[:2]
    normal=np.array([7/118,-np.sqrt(1-(7/118)**2)])
    c=section(t,-4.132)-center
    h=np.linalg.norm(c,axis=1)
    l=section(t,-18.143)-center
    w=l[(l[:,0]>29)&(l[:,0]<91)&(l@normal>23)&(l@normal<25)]
    return [w@normal-24,h[(h>20)&(h<23)]-22,h[(h>13)&(h<15)]-14]

def topology(t):
    xyz=np.ascontiguousarray(t)
    ids=np.unique(xyz.reshape(-1,3).view('<V12'),return_inverse=True)[1].reshape(-1,3)
    src=ids.ravel()
    dst=np.roll(ids,-1,axis=1).ravel()
    n=len(src)+1
    f=np.sort(src*n+dst)
    b=np.sort(src+n*dst)
    return dict(unmatched=int((f!=b).sum()),duplicate=int((f[1:]==f[:-1]).sum()),
        degenerate=int((np.linalg.norm(np.cross(xyz[:,1]-xyz[:,0],xyz[:,2]-xyz[:,0]),axis=1)==0).sum()))
   	
def evaluate(f):
    t=mesh(f)
    volume=0.
    for i in range(0,len(t),100000):
        a=t[i:i+100000].astype(float)
        assert np.isfinite(a).all()
        volume+=np.einsum('ij,ij->i',a[:,0],np.cross(a[:,1],a[:,2])).sum()/6
    return dict(sha=digest(f),triangles=len(t),volume=volume,topology=topology(t),
        sections=[dict(pv=float(np.ptp(v)),min=float(v.min()),max=float(v.max())) for v in features(t)])

def bosses(file):
    t=mesh(file)
    cad=mesh(MODELS/'rocker/rocker.stl')
    shift=(cad.min((0,1)).astype(float)+cad.max((0,1)))[:2]*.5
    measures=[]
    for x,y,r,z in [(-57,-28,22,-4.132),(61,-28,15,-8.1),(-21,37,17,-6.33)]:
        dist=np.linalg.norm(section(t,z)-([x,y]-shift),axis=1)
        rim=dist[abs(dist-r)<.5]
        measures.append(float(np.ptp(rim)))
    return measures

def blank_edge(file):
    # The R24 outer arc meets the original Y minimum at a tangent.
    # Include the last half-cell along the stock boundary in the check.
    cad=mesh(MODELS/'rocker/rocker.stl')
    shift=(cad.min((0,1)).astype(float)+cad.max((0,1)))[:2]*.5
    p=section(mesh(file),-18.143)-([-57,-28]-shift)
    p=p[(abs(p[:,0])<4)&(p[:,1]<-23)]
    nx=7/118
    d=np.where(p[:,0]<24*nx, np.linalg.norm(p,axis=1),p@[nx,-np.sqrt(1-nx*nx)])
    return float(np.max(abs(d-24)))

def blank_envelope(file, job):
    # The finishing passes stop on each side of the tangent, leaving a
    # short uncut flat. Compare against the actual two D4 endpoint disks.
    nc=job['code'].splitlines()
    assert nc[60348-1]=='G0 X-57.80491 Y-55.90000'
    assert nc[60473-1]=='G1 X-52.99982 Y-55.90000'
    assert job['setup']['tools'][3]['diameter']==4
    p=section(mesh(file),-18.143)
    p=p[(p[:,0]>=-57.80491)&(p[:,0]<=-52.99982)&(p[:,1]<-53)]
    d=np.minimum(abs(p[:,0]+57.80491),abs(p[:,0]+52.99982))
    h=np.maximum(-54,-55.9+np.sqrt(np.maximum(0,4-d*d)))
    return float(np.max(abs(p[:,1]-h)))

def verify(dll):
    OUT.mkdir(parents=True,exist_ok=True)
    a=Replay(dll)
    try:
        job=a(op='load',**read(BASE/'projects/rocker.axis'))
        result=dict(engine=digest(dll),segments=job['segments'])
        for name,surface in [('raw',False),('surface',True)]:
            file=OUT/(name+'.stl')
            a(op='export',path=str(file),time=LIVE,surface=surface)
            result[name]=evaluate(file)
            print(name,[round(v['pv'],6) for v in result[name]['sections']],result[name]['volume'],flush=True)
        json_save(OUT/'edges.json',result)
        for raw,smooth in zip(result['raw']['sections'],result['surface']['sections']):
            assert smooth['pv']<raw['pv']*.5,(raw,smooth)
            assert max(abs(smooth['min']),abs(smooth['max']))<.08
        assert abs(result['surface']['volume']/result['raw']['volume']-1)<.002
        assert not any(result['surface']['topology'].values())
        state=a(op='verify')
        assert not state['alarm'] and state['solid']==read(BASE/'checked/rocker.json')['base']['solid']
        file=OUT/'end.stl'
        a(op='export',path=str(file),time=job['total'],surface=True)
        result['end']=bosses(file)
        result['end_topology']=topology(mesh(file))
        assert not any(result['end_topology'].values())
        print('end',result['end'],flush=True)
        assert max(result['end'])<.06
        result['blank_tangent']=blank_edge(file)
        result['blank_tool_error']=blank_envelope(file,job)
        assert result['blank_tool_error']<.02, result['blank_tool_error']
        assert .05<result['blank_tangent']<.07, result['blank_tangent']
        json_save(OUT/'edges.json',result)
        a(op='export',path=str(OUT/'surface.stl'),time=LIVE,surface=True)
        assert result['surface']['sha']==digest(OUT/'surface.stl')
    finally:
        a.close()

if __name__=='__main__':
    verify(Path(sys.argv[1]).resolve() if len(sys.argv)>1 else DLL)
