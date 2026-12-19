"""Generate reproducible rest-milling proposals. Input programs remain untouched."""
import hashlib
import json
import sys
import time
from pathlib import Path
from verify_precision import ROOT, Replay, PARTS, digest, json_save

OUT = ROOT/'reports/axis511'
BASE = ROOT/'reports/axis510/after'
DLL = ROOT/'build/AXIS-CNC-v5.11.0/cnc_engine.dll'
# diameter, flute, length, holder, step, depth, A, C
CUTS = {
    'impeller': (2.7,35,44,22,.6,.8,22,60),
    'yoke': (5,65,78,18,.35,1.6,0,90),
    'rocker': (2,26,34,18,.23,.85,20,90),
    'gear': (2,27,34,18,.35,.8,20,0),
    'barrel': (3,70,80,18,.48,1.2,35,120),
}
def read(p):
    return json.loads(p.read_bytes())

def program_hash(job):
    return hashlib.sha256(job['code'].encode()).hexdigest()

def plan(axis, dll, key):
    old = read(BASE/(key+'.json'))
    job = axis(op='workpiece',key=key)
    assert program_hash(job)==old['code_hash']
    v = axis(op='verify')
    assert not v['alarm'] and v['solid']==old['base']['solid']
    print(key,'base',v['solid']['residual_mm3'],flush=True)
    opts = dict(zip('diameter flute length holder step depth angle c'.split(),
                    CUTS.get(key,(4,18,25,20,.3,.8,0,0))),feed=380,rpm=8200,refine=True)
    record = dict(key=key,sha=digest(dll),base=v,code_hash=program_hash(job),options=opts)
    t = time.perf_counter()
    try:
        p = axis(op='rest_plan',**opts)
    except ValueError as e:
        assert key in ('plate','rose') and '没有超差余料' in str(e),str(e)
        record['reason']=str(e)
        print(key,'skipped',str(e),flush=True)
    else:
        assert key in CUTS and p['before']==v['solid']
        assert p['fine']['before']==old['fine']['solid']
        assert p['gain']>0 and p['fine']['after']['residual_mm3'] < p['fine']['before']['residual_mm3']
        print(key,'plan',round(p['gain'],3),'left',round(p['after']['residual_mm3'],3),
            'fine',round(p['fine']['after']['residual_mm3'],3),'segments',p['segments'],
            'blocked',p['blocked'],'omitted',p['omitted'],flush=True)
        project=dict(setup=p.pop('setup'),code=p.pop('code'),geometry=axis(op='geometry'))
        file=OUT/'projects'/(key+'.axis')
        file.write_text(json.dumps(project,ensure_ascii=False,separators=(',',':')),encoding='utf8')
        record.update(plan=p,project=digest(file),proposed_code=program_hash(project))
    assert axis(op='verify')['solid']==v['solid']
    record['elapsed']=time.perf_counter()-t
    json_save(OUT/'after'/(key+'.json'),record)

if __name__=='__main__':
    for directory in ('projects','after'):
        (OUT/directory).mkdir(exist_ok=True,parents=True)
    dll=Path(sys.argv[1]).resolve() if len(sys.argv)>1 else DLL
    errors=[]
    for key in sys.argv[2:] or PARTS:
        a=Replay(dll)
        try:
            plan(a,dll,key)
        except Exception as e:
            import traceback
            traceback.print_exc()
            errors.append(key)
        finally:
            a.close()
    assert not errors,errors
