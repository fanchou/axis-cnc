"""Regenerate an external STEP die and compare off/on inclining ball finishing.
Run under FreeCAD Python. Input and output are for AXIS offline use only.
"""
import FreeCAD
import Part
import json, sys, tempfile, subprocess
from pathlib import Path
from verify_workpieces import Replay, CAMERA, ROOT, HERE, digest, json_save

def run(dll):
    dst=ROOT/'reports/axis58/die'
    dst.mkdir(parents=True, exist_ok=True)
    script=dll.parent/'data/flutter_assets/cad/advanced/solid_cam.py'
    if not script.exists(): script=HERE/'solid_cam.py'
    assert digest(script)==digest(HERE/'solid_cam.py')
    v=FreeCAD.Vector
    step=dst/'die.step'
    # Spherical die cavity. The blank has a 5 mm floor under the pole.
    blank=Part.makeBox(48,36,16,v(-24,-18,0))
    die=blank.cut(Part.makeSphere(22,v(0,0,27))).removeSplitter()
    assert len(die.Solids)==1 and die.isValid()
    die.exportStep(str(step))
    trial=dict(engine=digest(dll),step=digest(step),volume=die.Volume)
    a=Replay(dll)
    try:
        with tempfile.TemporaryDirectory() as tmp:
            def cam(*args):
                subprocess.run([sys.executable,'-I','-B',str(script.resolve()),'--out',tmp,*args],check=True)
            cam('--fit',str(step))
            cam('--generate','6','1.5','0','.125')
            p=json.loads((Path(tmp)/'cam.json').read_bytes())
            for method,finish in [('rough',None),('ball',dict(diameter=4.,step=.32,tilt=22.))]:
                j=a(op='solid_cam',path=str(Path(tmp)/'model.stl'),setup=p['setup'],code=p['code'],ball_finish=finish)
                v=a(op='verify')
                print(method,j['segments'],v['alarm'],v['solid']['residual_mm3'],v['solid']['missing_mm3'],flush=True)
                if finish:
                    assert j['setup']['tools'][-1]['ball'], 'No ball mill selected'
                    assert j['code'].count(' A')>80 and j['code'].count(' C')>80
                assert not v['alarm'] and v['solid']['deep']==0
                assert v['support']['bodies']==1 and not v['support']['loose'] and not v['support']['unsupported']
                assert not v['normal']['deep']
                project=dict(code=j['code'],setup=j['setup'],geometry=a(op='geometry'))
                json_save(dst/(method+'.axis'),project)
                a(op='load',**json.loads((dst/(method+'.axis')).read_bytes()))
                assert a(op='verify')['solid']==v['solid']
                CAMERA[method]=(.48,.8)
                a.shot(method,j['total'],dst/(method+'.png'))
                fine=a(op='refine')
                assert not fine['alarm'] and not fine['solid']['deep']
                side=a(op='lateral')
                trial[method]=dict(base=v['solid'],fine=fine['solid'],normal=v['normal'],segments=j['segments'],x=side['x'],y=side['y'])
                for key in ('base','fine','x','y'):
                    trial[method][key].pop('map',None)
                json_save(dst/'validation.json',trial)
        for key in ('base','fine','x','y'):
            assert trial['ball'][key]['residual_mm3']<.2*trial['rough'][key]['residual_mm3']
            assert trial['ball'][key]['missing_mm3']<.005
    finally:
        a.close()

if __name__=='__main__':run(Path(sys.argv[1]).resolve())
