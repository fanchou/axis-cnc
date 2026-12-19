"""Round-trip an asymmetric two-sided STEP rail using the desktop CAM entry.
Regression control intentionally omits the underside on the same CAD model.
"""
import FreeCAD
import Part
import argparse
from pathlib import Path
import json
import sys
import subprocess
import tempfile
from verify_workpieces import Replay, CAMERA, digest, DLL, OUT, HERE, json_save

def rail(path):
    def box(x0,y0,z0,w,d,h):
        return Part.makeBox(w,d,h,FreeCAD.Vector(x0,y0,z0))
    body=box(-82,-32,0,164,64,20)
    for tool in (
        box(-84,-34,15,168,13,7), box(-84,21,15,168,13,7),
        box(-84,-7,12,168,14,10),
        box(-84,-16,-1,168,12,4),box(9,-34,-1,18,68,3),
    ):
        body=body.cut(tool)
    body=body.removeSplitter()
    assert body.isValid() and len(body.Solids)==1
    body.exportStep(str(path))
    return body.Volume

def main():
    ap=argparse.ArgumentParser()
    ap.add_argument('--dll',type=Path,default=DLL)
    ap.add_argument('--out',type=Path,default=OUT/'rail')
    args=ap.parse_args()
    args.out.mkdir(exist_ok=True,parents=True)
    out=args.out.resolve()
    step=out/'guide.step'
    vol=rail(step)
    src=args.dll.parent/'data/flutter_assets/cad/advanced/solid_cam.py'
    if not src.exists():src=HERE/'solid_cam.py'
    assert digest(src)==digest(HERE/'solid_cam.py')
    records={'engine_sha256':digest(args.dll),'cam_sha256':digest(src),'step_mm3':vol}
    a=Replay(args.dll)
    try:
        with tempfile.TemporaryDirectory(prefix='axis-rail-') as tmp:
            folder=Path(tmp)
            def run(*args):
                subprocess.run([sys.executable,'-I','-B',str(src.resolve()),'--out',tmp,*args],check=True)
            run('--fit',str(step))
            for name,reverse in [('both',3),('no_back',0)]:
                run('--generate','6','2',str(reverse),'.25')
                p=json.loads((folder/'cam.json').read_bytes())
                j=a(op='solid_cam',code=p['code'],setup=p['setup'],path=str(folder/'model.stl'))
                project=dict(code=j['code'],setup=j['setup'],geometry=a(op='geometry'))
                json_save(out/(name+'.axis'),project)
                CAMERA[name]=(.33,.7)
                a.shot(name,j['total'],out/(name+'.png'))
                CAMERA[name]=(.33,-.77)
                a.shot(name,j['total'],out/(name+'-bottom.png'))
                v=a(op='verify')
                a(op='export',time=j['total'],path=str(out/(name+'.stl')))
                a(op='load',**json.loads((out/(name+'.axis')).read_bytes()))
                again=a(op='verify')
                assert again['solid']==v['solid'] and again['removed']==v['removed']
                fine=a(op='refine')
                probes=[a(op='probe',x=x,y=y,time=j['total']) for x,y in [(0,-10),(0,10),(18,10)]]
                records[name]=dict(segments=j['segments'],removed=v['removed'],profile=v['profile'],support=v['support'],
                                   solid=v['solid'],fine=fine['solid'],probes=probes,replayed=True)
                for r in (v,fine):
                    assert not r['alarm'] and not r['support']['loose'] and r['support']['bodies']==1
                    assert r['solid'].pop('map',None)
                    assert r['profile']['deep']==0 and r['profile']['high']==0
                    print(name,j['segments'],r['solid']['passed'],r['solid']['residual_mm3'],r['solid']['missing_mm3'])
                json_save(out/'validation.json',records)
    finally:
        a.close()
    expected=164*12*3+18*(64-12)*2
    for grid in ('solid','fine'):
        result,control=records['both'][grid],records['no_back'][grid]
        assert result['passed'] and abs(result['stock_mm3']-vol)<.01
        assert not control['passed'] and abs(control['residual_mm3']-expected)<.01
    assert abs(records['both']['removed']-records['no_back']['removed']-expected)<.01

if __name__=='__main__':
    main()
