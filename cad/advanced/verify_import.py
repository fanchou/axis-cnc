"""Exercise the same packaged CAM script used by the Flutter import dialog."""
from pathlib import Path
import sys
import subprocess
import tempfile
import json
import argparse
from verify_workpieces import Replay, DLL, OUT, MODELS, digest, json_save

def main():
    parser=argparse.ArgumentParser()
    parser.add_argument('--dll',type=Path,default=DLL)
    parser.add_argument('--out',type=Path,default=OUT)
    args=parser.parse_args()
    args.out.mkdir(exist_ok=True,parents=True)
    bundle=args.dll.resolve().parent/'data/flutter_assets/cad/advanced'
    src=bundle/'solid_cam.py'
    v=dict(dll=digest(args.dll),cam=digest(src),cases=[])
    axis=Replay(args.dll)
    try:
        for name in ('both','no_back'):
            project=json.loads((bundle/'models/rail'/(name+'.axis')).read_bytes())
            axis(op='load',**project)
            report=axis(op='verify')
            assert report['alarm'] is None and not report['profile']['high']
            assert report['solid']['residual_mm3']==(0 if name=='both' else 7776)
            v[name]=dict(passed=report['solid']['passed'],extra=report['solid']['residual_mm3'])
        for key,suffix,dia,step,rear in [('rocker','step',6,2,4),('gear','stl',2.6,1.6,0)]:
            with tempfile.TemporaryDirectory(prefix='axis-import-') as folder:
                path=MODELS/key/(key+'.'+suffix)
                def run(*args):
                    subprocess.run([sys.executable,'-I','-B',str(src),'--out',folder,*args],check=True,cwd=folder)
                run('--fit',str(path.resolve()))
                run('--generate',str(dia),str(step),str(rear),'.25')
                geom=Path(folder)/'model.stl'
                plan=json.loads((Path(folder)/'cam.json').read_bytes())
                assert plan['sha256']==digest(geom)
                material={'rocker':'titanium','gear':'steel'}[key]
                plan['setup']['material']=material
                job=axis(op='solid_cam',path=str(geom),setup=plan['setup'],code=plan['code'])
            # The UI deletes the temporary mesh before the inspection.
            result=axis(op='verify')
            assert result['material']['id']==material
            preset=next(p for p in job['materials'] if p['id']==material)
            assert all(result['material'][k]==preset[k] for k in ['kc','density'])
            assert not result['alarm'] and result['solid']['available']
            assert result['solid']['coverage_pct']>93
            result['solid'].pop('map')
            record=dict(file=path.name,source=digest(path),segments=job['segments'],tool=dia,step=step,
                        rear=rear,removed_mm3=result['removed'],solid=result['solid'],material=result['material'])
            v['cases'].append(record)
            print(path.name,job['segments'],result['removed'],result['solid']['coverage_pct'])
        axis(op='workpiece',key='plate')
        axis(op='verify')
        fine=axis(op='refine')
        assert fine['alarm'] is None and fine['solid']['available']
        fine['solid'].pop('map')
        v['plate_refine']=fine
    finally:
        axis.close()
    json_save(args.out/'imports.json',v)

if __name__=='__main__':
    main()
