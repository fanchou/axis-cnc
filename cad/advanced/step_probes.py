"""Evaluate points on trimmed OCCT faces in the same XY/Z datum as the STL.
Run in FreeCAD Python. Only writes inspection inputs, never an NC program."""
import FreeCAD
import Part
from pathlib import Path
import numpy as np
import json
import hashlib
import sys

ROOT=Path(__file__).resolve().parents[2]
MODELS=ROOT/'cad/advanced/models'
OUT=ROOT/'reports/precision/step'
KEYS=('plate','gear','rocker','yoke','barrel','impeller','rose')

def sample(key):
    source=MODELS/key
    path=source/(key+'.step')
    geom=Part.read(str(path.resolve()))
    assert len(geom.Solids)==1 and geom.isValid()
    model=geom.Solids[0]
    stl=(source/(key+'.stl')).read_bytes()
    pts=np.frombuffer(stl,offset=84,dtype=[('n','<3f'),('p','<9f'),('a','<u2')])['p'].reshape(-1,3)
    offset=(pts.min(0)+pts.max(0))*.5
    offset[2]=pts[:,2].max()
    # Sample CAD parameters independently of the tessellation. Keep only
    # points on the trimmed face and skip singular surface parameters.
    faces=model.Faces
    area=model.Area
    samples=[]
    missed=0
    for index,f in enumerate(faces):
        u0,u1,v0,v1=f.ParameterRange
        if not np.all(np.isfinite([u0,u1,v0,v1])):continue
        want=min(25,1+int(520*f.Area/area))
        found=0
        for j in range(1,want*10+17):
            u=u0+(u1-u0)*((.5+(j-1)*.7548776662466927)%1)
            v=v0+(v1-v0)*((.5+(j-1)*.5698402909980532)%1)
            try:
                pt=f.valueAt(u,v)
                if not f.isInside(pt,1e-6,True):continue
                n=f.normalAt(u,v)
                if not .999<n.Length<1.001:continue
            except (RuntimeError,ValueError,Part.OCCError):
                continue
            samples.append([index+1,*[float(x)-float(y) for x,y in zip(pt,offset)],*list(n)])
            found+=1
            if found==want:break
        missed+=int(not found)
    assert 0<len(samples)<=4096,(key,len(samples))
    info=dict(key=key,step=hashlib.sha256(path.read_bytes()).hexdigest(),mesh=hashlib.sha256(stl).hexdigest(),
              step_volume_mm3=model.Volume,offset=offset.tolist(),faces=len(faces),unprobed_faces=missed,
              rows=samples)
    OUT.mkdir(parents=True,exist_ok=True)
    (OUT/(key+'.json')).write_text(json.dumps(info,separators=(',',':'),allow_nan=False),encoding='utf8')
    print(key,len(faces),len(samples),missed,flush=True)

if __name__=='__main__':
    for key in sys.argv[1:] or KEYS: sample(key)
