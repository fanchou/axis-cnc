"""Replan beyond 5.15's truncated three-direction run. Simulation only."""
import FreeCAD
import time
from pathlib import Path
from verify_axis515 import ROOT,OUT as PREV,read,Replay,program_hash,json_save,digest

OUT=ROOT/'reports/axis516'
WORK=ROOT/'build/axis516'
ENGINE=WORK/'planner.dll'
if not ENGINE.is_file():ENGINE=ROOT/'build/AXIS-CNC-v5.16.0/cnc_engine.dll'

def extra(key='impeller',engine=ENGINE,second=False,**changes):
    WORK.mkdir(parents=True,exist_ok=True)
    OUT.mkdir(parents=True,exist_ok=True)
    t=time.monotonic()
    prior=read(PREV/(key+'.json'))
    f=PREV/'projects'/(key+'.axis')
    assert digest(f)==prior['project']
    a=Replay(engine)
    try:
        job=a(op='load',**read(f))
        assert program_hash(job)==prior['hash']
        original=prior['report']['solid']
        if second:
            source=job['code'].rstrip()[:-3]+(WORK/(key+'-extra.nc')).read_text(encoding='utf8')
            job=a(op='load',setup=job['setup'],code=source,retain=True,keep_target=True)
            original=read(OUT/(key+'-extra.json'))['after']
        opt=dict(prior['source']['proposal']['options'])
        opt.update(angle=22,c=150,step=.5)
        if second:opt.update(angle=32,c=14,step=.4)
        opt.update(changes)
        print(key,'preview',opt,flush=True)
        r=a(op='rest_auto',**opt)
        assert r['before']==original
        code=r.pop('code')
        prefix=job['code'].rstrip()[:-3]
        assert code.startswith(prefix) and r['checks']['adaptive']['deep']==0
        assert r['setup']==job['setup']
        name=key+('-second' if second else '-extra')
        (WORK/(name+'.nc')).write_text(code[len(prefix):],encoding='utf8',newline='\n')
        r.update(options=opt,engine=digest(engine),base=program_hash(job),
                 elapsed=time.monotonic()-t)
        json_save(OUT/(name+'.json'),r)
        print(key,'gained',r['gain'],r['segments'],r['elapsed'],flush=True)
        print(r['trials'])
    finally:
        a.close()

if __name__=='__main__':
    extra()
    extra(second=True)
