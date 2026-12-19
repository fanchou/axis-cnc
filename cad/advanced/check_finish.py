"""Render identical live stock with two AXIS builds, without changing the NC or CAD."""
from verify_workpieces import Replay, png, ROOT, digest, json_save
import numpy as np
import ctypes as ct
import argparse
from pathlib import Path
import tempfile

def ring_amplitude(a):
    """Measure the former procedural radial harmonic on an untouched brass face."""
    w,h=1024,768
    addr=a.render(a.ptr,w,h,0,.2,1.55,1.25,32)
    rgb=np.frombuffer(ct.string_at(addr,w*h*4),np.uint8).reshape(h,w,4)
    data=a.dll.cnc_data(a.ptr)
    assert data[16]==0
    matrix=np.array(data[32:48]).reshape(4,4)
    r=4+np.arange(1024)*np.pi*2*20/(6.5*1024)
    angle=np.arange(96)[:,None]*np.pi*2/96
    xy=np.stack((r*np.cos(angle),r*np.sin(angle)),axis=-1)
    clip=xy@matrix[:2]+matrix[3]
    px=(clip[:,:,:2]/clip[:,:,3:]+[1,-1])*[w/2,-h/2]
    i,j=px.astype(int).transpose(2,0,1)
    signal=rgb[j,i,1].mean(axis=0)
    signal-=np.polyval(np.polyfit(r,signal,3),r)
    return float(abs(signal@np.exp(6.5j*r))*2/len(r))

def measure(frame,w,h):
    # Absolute second differences in the interior of the part. This measures
    # pixel contrast, not surface roughness. Also includes real edges and detail.
    rgb=np.frombuffer(frame,np.uint8).reshape(h,w,4)[:,:,:3].astype(np.float32)
    y,x=np.ogrid[:h,:w]
    mask=((x-w*.5)**2+(y-h*.5)**2)<(.19*h)**2
    gray=rgb@np.array([.2126,.7152,.0722],dtype=np.float32)
    contrast=sum(abs(np.roll(gray,1,i)+np.roll(gray,-1,i)-2*gray) for i in (0,1))*.5
    return round(float(contrast[mask].mean()),4)

def capture(dll,part,out,full):
    out.mkdir(parents=True,exist_ok=True)
    a=Replay(dll)
    try:
        j=a(op='workpiece',key=part)
        t=j['total']
        stats={}
        def image(key,yaw,elevation,zoom,flags=32,time=t,width=896,height=638):
            addr=a.render(a.ptr,width,height,time,yaw,elevation,zoom,flags)
            assert addr
            d=a.dll.cnc_data(a.ptr)
            assert d[22]==0 and abs(d[10]-time)<.01
            frame=ct.string_at(addr,width*height*4)
            if key:
                png(out/(key+'.png'),width,height,frame)
                stats[key]=dict(contrast=measure(frame,width,height),removed=d[16],ms=d[31])
            return d[31]
        if full:
            if part=='rose':
                stats['blank_ring_amplitude']=ring_amplitude(a)
            image('cad',.28,.88,1.19,1<<19,0)
            image('blank',.28,.88,1.19,time=0)
            image('partial',.32,.73,1.3,time=t*.54)
        image('front',.28,.88,1.19)
        image('detail',.29,.85,2.45)
        image('back',.34,-.79,1.4)
        image('side',.4,.18,1.5)
        image('top',0,1.56,1.25)
        image('far',.28,.88,.88)
        times=[image(None,.28+i*.013,.88,1.19) for i in range(15)]
        if full:
            image('large',.27,.97,1.5,width=1920,height=1200)
            image('columns',.28,.88,1.19,32|(1<<22))
            image('heat',.28,.88,1.19,40)
            image('restored',.28,.88,1.19)
            assert digest(out/'restored.png')==digest(out/'front.png')
            with tempfile.TemporaryDirectory() as tmp:
                p=Path(tmp)/'stock.stl'
                a(op='export',time=t,path=str(p))
                stats['export_sha256']=digest(p)
            v=a(op='verify')
            assert v['alarm'] is None
            v['solid'].pop('map',None)
            stats['solid']=v['solid']
            stats['support']=v['support']
        stats['median_ms']=np.median(times)
        stats['dll']=digest(dll)
        stats['segments']=j['segments']
        json_save(out/'metrics.json',stats)
        print(part,[(k,q['contrast']) for k,q in stats.items() if type(q)==dict and 'contrast' in q],
              'ms',stats['median_ms'],flush=True)
    finally:
        a.close()

if __name__=='__main__':
    p=argparse.ArgumentParser()
    p.add_argument('dll',type=Path)
    p.add_argument('tag')
    p.add_argument('--parts',nargs='+',default=['rose'])
    p.add_argument('--full',action='store_true')
    args=p.parse_args()
    for key in args.parts:
        capture(args.dll,key,ROOT/'reports/finish'/args.tag/key,args.full)

