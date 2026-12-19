"""Re-open saved projects and independently repeat four grid, STEP, ATC and exported STL checks."""
import sys
from pathlib import Path
from plan_axis511 import OUT, BASE, DLL, read, digest, json_save, PARTS, Replay
from verify_precision import summary
from check_tool_changes import inspect


def check(axis, dll, key):
    proposed=read(OUT/'after'/(key+'.json'))
    old=read(BASE/(key+'.json'))
    assert proposed['sha']==digest(dll)
    if 'plan' in proposed:
        path=OUT/'projects'/(key+'.axis')
        assert proposed['project']==digest(path)
        job=axis(op='load',**read(path))
    else:
        job=axis(op='workpiece',key=key)
    cycles=inspect(axis,job) if job['changes'] else []
    print(key,'ATC',len(cycles),flush=True)
    now=summary(axis,key,dll,'checked',output=OUT,comparison=BASE,loaded=job)
    now['cycles']=cycles
    now['lateral']=axis(op='lateral')
    s=now['base']['solid']
    extra=proposed.get('plan')
    if extra:
        assert now['code_hash']==proposed['proposed_code']
        assert s==extra['after'] and now['fine']['solid']==extra['fine']['after']
        assert len(cycles)==len(old['cycles'])+extra['cycles']
    else:
        assert now['code_hash']==old['code_hash']
        assert s==old['base']['solid'] and now['fine']['solid']==old['fine']['solid']
        assert now['export']['sha256']==old['export']['sha256']
    step=now['cad_samples']
    print(key,'STEP',step['excess'],step['unresolved'],'XY deep + left',
          [(now['lateral'][k]['deep'], round(now['lateral'][k]['residual_mm3'],3)) for k in 'xy'],flush=True)
    assert not step['short']
    for k in 'xy':
        a=now['lateral'][k]
        b=old['lateral'][k]
        assert a['step']==b['step'] and a['deep']<=b['deep'] and a['residual_mm3']<=b['residual_mm3']+.005
    point=s['access']['hidden_at'] or s['left_at'] or [0.,0.]
    for plane,k in [('xz',1),('yz',0)]:
        count=round(job['setup'][['width','depth'][k]]/s['step'][k])
        i=min(count-1,max(0,int(point[k]/s['step'][k]+count*.5)))
        row=axis(op='section',plane=plane,index=i)
        assert row['plane']==plane and row['index']==i
        for name,t in [('extra_mm2',1),('missing_mm2',2)]:
            area=sum(b-a for strips in row['columns'] for a,b in strips[t])*row['pitch']
            assert abs(area-row[name])<.0001
        json_save(OUT/'checked'/(key+'-'+plane+'.json'),row)
    json_save(OUT/'checked'/(key+'.json'),now)
    print('checked',key,flush=True)


if __name__=='__main__':
    dll=Path(sys.argv[1]).resolve() if len(sys.argv)>1 else DLL
    errors=[]
    for key in sys.argv[2:] or PARTS:
        a=Replay(dll)
        try:
            check(a,dll,key)
        except Exception:
            import traceback
            traceback.print_exc()
            errors.append(key)
        finally:
            a.close()
    assert not errors,errors
