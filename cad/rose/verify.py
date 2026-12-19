"""Run the actual packaged engine, capture real stock, and round-trip the project."""
from design import *
import base64,sys,ctypes as ct,zipfile
sys.path.insert(0,str(ROOT/'cad/advanced'))
from verify_workpieces import Replay,png

def verify(dll):
    REPORT.mkdir(parents=True,exist_ok=True)
    plan=json.loads((OUT/'cam.json').read_bytes())
    a=Replay(dll)
    try:
        j=a(op='workpiece',key='rose')
        assert j['design'] and j['ended'] and j['setup']['material']=='brass'
        assert j['code']==plan['code'] and j['flip'] and j['part']['key']=='rose'
        geometry=a(op='geometry')
        assert base64.b64decode(geometry['stl'])==(OUT/'rose.stl').read_bytes()
        path=REPORT/'rose.axis'
        save(path,dict(setup=j['setup'],code=j['code'],geometry=geometry))
        print('job',j['total'],j['flip'],j['segments'],j['model'],flush=True)
        def capture(name,at,yaw=.28,el=.92,scale=1.19,flags=32):
            w,h=1216,864
            p=a.render(a.ptr,w,h,at,yaw,el,scale,flags)
            assert p
            d=a.dll.cnc_data(a.ptr)
            assert not d[22]
            png(REPORT/(name+'.png'),w,h,ct.string_at(p,w*h*4))
            return dict(image=name+'.png',seconds=d[10],line=int(d[11]),removed_mm3=d[16],segment=int(d[23]))
        duration=j['total']
        flip=j['flip']
        frames=[capture('cad',0,flags=1<<19),capture('blank',0),
                capture('rear',flip-1.0),capture('flip',flip+.002),capture('rough',flip+(duration-flip)*.08),
                capture('machining',flip+(duration-flip)*.36,el=.52,scale=1.03,flags=4),
                capture('result',duration),capture('underside',duration,.34,-.79),
                capture('side',duration,.42,.045)]
        print('frames',frames,flush=True)
        assert all(a['removed_mm3']<=b['removed_mm3']+1e-5 for a,b in zip(frames,frames[1:]))
        v=a(op='verify')
        assert abs(v['removed']-frames[-1]['removed_mm3'])<1e-5 and abs(v['time']-duration)<.0001
        assert len(v['process']['tools'])==4 and all(t['volume']>0 for t in v['process']['tools'])
        stock=CACHE/'cut.stl'
        mesh=a(op='export',time=duration,path=str(stock))
        print('actual stock mesh',mesh,flush=True)
        with zipfile.ZipFile(REPORT/'cut-stl.zip','w',zipfile.ZIP_DEFLATED,compresslevel=3) as z:
            z.write(stock,'rose-cut-0.125.stl')
        replay=a(op='load',**json.loads(path.read_bytes()))
        assert replay['model']==j['model'] and replay['segments']==j['segments']
        again=a(op='verify')
        assert all(again[k]==v[k] for k in ('time','alarm','profile','deviation','support','solid','material'))
        fine=a(op='refine')
        for result in (v,fine):
            s=result['support']
            assert result['alarm'] is None and s['bodies']==1 and not s['unsupported'] and not s['loose']
            result['solid'].pop('map',None)
            print(result['solid'],flush=True)
            assert result['solid']['passed'] and result['profile']['deep']==result['profile']['high']==0
        v['process'].pop('curve',None)
        report=dict(model=j['model'],project_sha256=sha(path),step_sha256=sha(OUT/'rose.step'),
            stl_sha256=sha(OUT/'rose.stl'),dll_sha256=sha(dll),stock_sha256=sha(stock),stock_triangles=mesh['triangles'],
            toolpath_sha256=hashlib.sha256(j['code'].encode()).hexdigest(),
            segments=j['segments'],time_s=duration,flip_s=flip,setup=j['setup'],operations=plan['operations'],
            project_replay_equal=True,frames=frames,regular=v,fine=fine)
        save(REPORT/'verification.json',report)
    finally:a.close()
if __name__=='__main__':
    verify(ROOT/'build/AXIS-CNC-v5.5.0/cnc_engine.dll')
