"""Recreate the selected NC from the previous release and the original STL.

The default compares all regenerated programs to the staged projects. Use
--install explicitly to install verified patches and validation programs.
The full multi-grid qualification is a separate verify_axis520.py step.
"""
from ctypes import c_float
from plan_axis520 import (sys, shutil, WORK, PROJECTS, PATCH, CURVED, FIXED, LEVELS,
    ROOT, BASE, source, perimeters, Replay, read, write, curved, evaluate, original)
from select_axis520 import choose, NAMES
from rose520 import generate
from verify_axis520 import DLL

# Only the depths and tool order are selected manually. Offsets and contact
# positions are regenerated from the two stock-relative views of the mesh.
WALLS={
    'rocker': ([(6,4.)],[(4,h) for h in (3.,4.,6.,7.,9.,12.,14.,16.,28.)]),
    'gear': ([(8,3.)],LEVELS['gear'][1]),
    'barrel': ([(2,3.),(2,5.),(2,9.)],LEVELS['barrel'][1]),
}
def candidate(k,a):
    if k in CURVED:
        return curved(k,a)
    if k=='rose':
        return generate(a)
    if k in WALLS:
        return perimeters(k,source(k),WALLS[k],margin=.00014,delta=0.,sample=.00004)
    return perimeters(k,source(k))

def rebuild(keys,install=False):
    WORK.mkdir(exist_ok=True,parents=True)
    if install:
        PROJECTS.mkdir(exist_ok=True,parents=True)
        PATCH.mkdir(exist_ok=True)
    for k in keys:
        p=PROJECTS/(k+'.axis')
        if k in FIXED:
            if install:shutil.copyfile(original(k),p)
            assert read(p)==source(k)
            continue
        a=Replay(DLL if k in CURVED else BASE)
        try:
            j=candidate(k,a)
            job=a(op='load',**j)
            if k=='impeller':
                # Offsets use nominal tool diameter, while NC tool records use f32.
                j['setup']['tools'][-1]['diameter']=c_float(2.8).value
            assert job['code']==j['code'] and job['setup']==j['setup'] and a(op='geometry')==j['geometry']
            if install:
                if k in CURVED:
                    write(p,j)
                    shutil.copyfile(p,ROOT/'cad/advanced/validation'/p.name)
                else:
                    assert evaluate(k,j,a,NAMES[k]) is not None
                    choose(k,NAMES[k])
            assert read(p)==j, k
            print(k,job['segments'],'matched',flush=True)
        finally:a.close()

if __name__=='__main__':
    rebuild([k for k in sys.argv[1:] if k!='--install'] or [*CURVED,*FIXED,*NAMES],
        '--install' in sys.argv)
