"""Check the seven shipping jobs against 5.11. Measurements use unmodified CPU stock."""
import ctypes as ct
import sys
import time
from pathlib import Path
import numpy as np
from plan_axis511 import PARTS, DLL as OLD, program_hash
from verify_axis512 import BASE, DLL, OUT, LIVE, Replay, read, json_save, digest, png


def load(a,key):
    f=BASE/'projects'/(key+'.axis')
    return a(op='load',**read(f)) if f.exists() else a(op='workpiece',key=key)


def picture(a,name,t,angle,w=1536,h=960,flags=32):
    address=a.render(a.ptr,w,h,t,*angle,flags)
    assert address and not a.dll.cnc_data(a.ptr)[22]
    raw=ct.string_at(address,w*h*4)
    png(OUT/(name+'.png'),w,h,raw)
    return raw


def compare(dll):
    for engine,prefix in [(OLD,'old-'),(dll,'')]:
        a=Replay(engine)
        try:
            j=load(a,'rocker')
            picture(a,prefix+'live',LIVE,(.65,.74,1.25))
            assert int(a.dll.cnc_data(a.ptr)[11])==63311
            final=picture(a,prefix+'end',j['total'],(.31,.51,1.58))
            picture(a,prefix+'front',j['total'],(.11,.28,1.68))
            picture(a,prefix+'boss',j['total'],(.31,.51,1.58),2880,1764)
            # The surface should not depend on the path through the timeline.
            address=a.render(a.ptr,1536,960,j['total'],.31,.51,1.58,32|(1<<22))
            assert address
            raw=ct.string_at(address,1536*960*4)
            if engine==OLD:
                baseline=raw
            else:
                assert raw==baseline
                assert final==picture(a,'end',j['total'],(.31,.51,1.58))
        finally:
            a.close()


def check(dll, key):
    a=Replay(dll)
    try:
        job=load(a,key)
        ref=read(BASE/'checked'/(key+'.json'))
        assert program_hash(job)==ref['code_hash']
        tick=time.perf_counter()
        v=a(op='verify')
        assert not v['alarm'] and abs(v['time']-job['total'])<.001
        assert v['solid']==ref['base']['solid'] and v['support']==ref['base']['support']
        assert abs(v['removed']-ref['base']['removed'])<.0001
        play=time.perf_counter()-tick
        tick=time.perf_counter()
        picture(a,'case-'+key,job['total'],PARTS[key],1024,704)
        data=a.dll.cnc_data(a.ptr)
        assert abs(data[16]-v['removed'])<.001
        draw=time.perf_counter()-tick
        old=OUT/(key+'-check.stl')
        n=a(op='export',path=str(old),time=job['total'])
        sha=digest(old)
        assert sha==ref['export']['sha256'],key
        assert n['triangles']==ref['export']['triangles'] and not n['surface']
        old.unlink()
        print(key,job['segments'],'unchanged', round(v['removed'],4),round(play,2),round(draw,2),flush=True)
        return dict(segments=job['segments'],code=ref['code_hash'],raw=sha,triangles=n['triangles'],
                    removed=v['removed'],remaining=v['solid']['residual_mm3'],alarm=v['alarm'],
                    support=v['support'],same_solid=True,verify_s=play,render_png_s=draw)
    finally:
        a.close()


def timing(dll,key,windows):
    a=Replay(dll)
    w,h=2752,1174
    frames=65
    step=.04
    try:
        job=load(a,key)
        result=[]
        for t in windows:
            assert 0<=t<job['total']-frames*step
            elapsed=[]
            cut=[]
            for i in range(-1,frames):
                s=time.perf_counter()
                addr=a.render(a.ptr,w,h,t+i*step,.31+i*.001,.51,1.42,32)
                elapsed.append(1000*(time.perf_counter()-s))
                data=a.dll.cnc_data(a.ptr)
                assert addr and not data[22]
                cut.append(data[16])
            median,p95=np.percentile(elapsed[1:],[50,95])
            assert cut[-1]>cut[0]
            result.append(dict(key=key,t=t,frames=frames,dt=step,w=w,h=h,seek_ms=elapsed[0],
                               median_ms=median,p95_ms=p95,max_ms=max(elapsed[1:]),cut_mm3=cut[-1]-cut[0]))
            print(key,t,round(median,2),round(p95,2),round(cut[-1]-cut[0],5),flush=True)
        return result
    finally:
        a.close()


if __name__=='__main__':
    dll=Path(sys.argv[1]).resolve() if len(sys.argv)>1 else DLL
    OUT.mkdir(parents=True,exist_ok=True)
    engines=dict(engine=digest(dll),previous=digest(OLD))
    mode=sys.argv[2] if len(sys.argv)>2 else 'all'
    if mode in ('all','cases'):
        compare(dll)
        cases={}
        for key in ('rocker','plate','gear','yoke','rose','barrel','impeller'):
            cases[key]=check(dll,key)
            json_save(OUT/'cases.json',dict(**engines,cases=cases))
    if mode in ('all','timing'):
        rows=timing(dll,'rocker',[744.4,29458.67])+timing(dll,'impeller',[180722.3])
        json_save(OUT/'performance.json',dict(**engines,frames=rows))
