"""Make a monolithic machined socket and its independent STEP control points."""
import FreeCAD as App
import Part
import json, sys, subprocess, shutil
from pathlib import Path
from verify_axis516 import ROOT, read, digest, Replay
import step_probes

OUT=ROOT/'reports/axis519'
FOLDER=OUT/'import/bowl'
FLOW=dict(lead=5., lean=3., max_tilt=24., scallop=.004)
FINISH=dict(diameter=3., step=.24, tilt=24., precision=True, flow=FLOW)

def generate(a,cam):
    key='bowl'
    folder=FOLDER
    folder.mkdir(exist_ok=True,parents=True)
    model=folder/'bowl.step'
    blank=Part.makeBox(26,20,9,App.Vector(-13,-10,0))
    ball=Part.makeSphere(13,App.Vector(1.5,0,18))
    solid=blank.cut(ball)
    assert solid.isValid() and len(solid.Solids)==1
    solid.exportStep(str(model))
    def apply(*args):
        subprocess.run([sys.executable,'-I','-B',str(cam.resolve()),'--out',str(folder),*args],check=True)
    apply('--fit',str(model))
    fit=read(folder/'fit.json')
    print(fit['strategy'])
    apply('--precision','--generate','4','1','0','.125','--finish','2')
    plan=read(folder/'cam.json')
    assert plan['sha256']==fit['sha256']==digest(folder/'model.stl')
    j=a(op='solid_cam',setup=plan['setup'],code=plan['code'],path=str(folder/'model.stl'),ball_finish=FINISH)
    print('program',j['segments'],j['timeline']['seconds'],j['timeline']['joint_segments'])
    p=folder/'bowl.axis'
    p.write_text(json.dumps(dict(setup=j['setup'],code=j['code'],geometry=a(op='geometry')),
        separators=(',',':'),ensure_ascii=False),encoding='utf8')
    shutil.copyfile(folder/'model.stl',folder/'bowl.stl')
    step_probes.MODELS=OUT/'import'
    step_probes.OUT=OUT/'probes'
    step_probes.sample(key)
    return j

if __name__=='__main__':
    a=Replay(Path(sys.argv[1]) if len(sys.argv)>1 else ROOT/'build/AXIS-CNC-v5.19.0/cnc_engine.dll')
    try:
        j=generate(a,Path(__file__).with_name('solid_cam.py'))
        v=a(op='inspect_all')
        print('alarm',v['alarm'],'qualified',v['qualified'],v['rotary'])
        for key in ('solid','adaptive','lateral','normal'):
            print(key,str(v[key])[:1300])
        assert not v['alarm'] and j['timeline']['joint_segments']>100
        if '--save' in sys.argv:
            shutil.copyfile(FOLDER/'bowl.axis',Path(__file__).with_name('validation')/'bowl.axis')
    finally:a.close()
