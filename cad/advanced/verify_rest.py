"""A narrow two-sided STEP slot must not be filled in by CAM or ignored.
Exercise the very same isolated script, Rust command and exported state as AXIS.
"""
import FreeCAD
import Part
import argparse,json,subprocess,sys,tempfile
from pathlib import Path
from verify_workpieces import Replay, CAMERA, digest, ROOT, HERE, json_save

def check(dll,target=ROOT/'reports/precision/slots'):
    target.mkdir(exist_ok=True,parents=True)
    src=dll.parent/'data/flutter_assets/cad/advanced/solid_cam.py'
    if not src.exists():src=HERE/'solid_cam.py'
    assert digest(src)==digest(HERE/'solid_cam.py')
    step=target/'slots.step'
    v=FreeCAD.Vector
    shape=Part.makeBox(60,40,12,v(-30,-20,0))
    shape=shape.cut(Part.makeBox(62,4,5,v(-31,3,8))).cut(Part.makeBox(62,5,4,v(-31,-9,-1)))
    assert shape.isValid() and len(shape.Solids)==1
    shape.exportStep(str(step))
    records={}
    a=Replay(dll)
    try:
        with tempfile.TemporaryDirectory() as tmp:
            def run(*args):
                subprocess.run([sys.executable,'-I','-B',str(src.resolve()),'--out',tmp,*args],check=True)
            run('--fit',str(step))
            for name,options in [('rough',[]),('finish',['--finish','3'])]:
                run('--generate','6','2','3','.125',*options)
                p=json.loads((Path(tmp)/'cam.json').read_bytes())
                j=a(op='solid_cam',code=p['code'],setup=p['setup'],path=str(Path(tmp)/'model.stl'))
                result=a(op='verify')
                assert not result['alarm']
                fine=a(op='refine')
                assert fine['alarm'] is None
                CAMERA[name]=(.43,.82)
                a.shot(name,j['total'],target/(name+'.png'))
                axis=target/(name+'.axis')
                json_save(axis,dict(code=j['code'],setup=j['setup'],geometry=a(op='geometry')))
                a(op='load',**json.loads(axis.read_bytes()))
                assert a(op='verify')['solid']==result['solid']
                records[name]=dict(segments=j['segments'],tools=j['setup']['tools'],base=result['solid'],fine=fine['solid'],removed=result['removed'])
                print(name,result['solid']['residual_mm3'],fine['solid']['residual_mm3'],flush=True)
        for grid in ('base','fine'):
            old=records['rough'][grid]
            new=records['finish'][grid]
            assert not old['passed'] and old['residual_mm3']>1000
            assert new['passed'] and new['deep']==0 and new['residual_mm3']<.01
        assert len(records['finish']['tools'])==4
        json_save(target/'validation.json',dict(engine=digest(dll),step=digest(step),cases=records))
    finally:
        a.close()
if __name__=='__main__':
    check(Path(sys.argv[1]).resolve(),Path(sys.argv[2]).resolve() if len(sys.argv)>2 else ROOT/'reports/precision/slots')
