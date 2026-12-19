"""Repeatable checks of actual NC outcomes, run via FreeCAD Python."""
import FreeCAD
from extra_flanks516 import PREV, ROOT, OUT, WORK, ENGINE, read, Replay, digest, program_hash, json_save
import sys, json, time

PARTS=('barrel','yoke','gear','impeller')


def project(k):
    file=PREV/'projects'/(k+'.axis')
    assert digest(file)==read(PREV/(k+'.json'))['project']
    return read(file)


def sample(a,key):
    src=read(ROOT/'reports/precision/step'/(key+'.json'))
    assert src['step']==read(PREV/(key+'.json'))['step']['step']
    return a(op='normal_probes',points=[p[1:] for p in src['rows']])


def flags(key,distances):
    src=read(ROOT/'reports/precision/step'/(key+'.json'))
    assert len(distances)==len(src['rows'])
    return [(row[0],None if d is None else round(d,6))
        for row,d in zip(src['rows'],distances) if d is None or d>.05 or d<-.02]


def show(key,v,values):
    print('alarm',v['alarm'],flush=True)
    if v['alarm']:return
    s=v['solid']
    n=v['normal']
    print(key,'left',round(s['residual_mm3'],5),'missing',round(s['missing_mm3'],7),'high/deep',s['high'],s['deep'],
          'normal',n['high'],n['deep'],n['unresolved'],'max flex', round(v['process']['flex_um'],4),flush=True)
    issues=flags(key,values)
    print('STEP',len(issues),issues[:35],flush=True)
    if 'refine' in v:
        print('fine',v['refine']['alarm'],[(round(e['residual_mm3'],5),e['high'],e['deep'],round(e['missing_mm3'],6))
               for e in [v['refine']['solid'],v['adaptive'],v['lateral']['x'],v['lateral']['y']]],flush=True)


def improved(k,v,values):
    prev=read(PREV/(k+'.json'))
    assert not v['alarm'] and v['support']['bodies']==1 and not v['support']['loose']
    assert v['solid']['deep']==0 and not v['normal']['deep']
    assert v['process']['ratio']<=1 and v['solid']['residual_mm3']<prev['report']['solid']['residual_mm3']
    assert all(d is None or d>=-.02 for d in values)
    if k=='gear':
        assert max(d for _,d in flags(k,values) if d is not None)<.17 if flags(k,values) else True
    else:
        assert len(flags(k,values))<len(flags(k,prev['probes']))
    if 'refine' in v:
        assert not v['refine']['alarm'] and not v['unavailable'] and not v['refine']['solid']['deep']
        assert v['refine']['solid']['residual_mm3']<prev['report']['refine']['solid']['residual_mm3']
        assert v['transfer']['passed'] and not v['adaptive']['deep']
        assert not v['lateral']['x']['deep'] and not v['lateral']['y']['deep']


def attempt(k,job,label='',full=False,dll=ENGINE,save=False):
    t=time.monotonic()
    a=Replay(dll)
    try:
        j=a(op='load',**job)
        print(k,label,'segments',j['segments'],'lines',len(j['code'].splitlines()),flush=True)
        v=a(op='inspect_all' if full else 'verify')
        values=[] if v['alarm'] else sample(a,k)
        show(k,v,values)
        if v['alarm']:
            ix=v['alarm']['line']-1
            print(j['code'].splitlines()[max(ix-2,0):ix+3],flush=True)
        name=WORK/(k+'-'+label+'.json')
        json_save(name,dict(engine=digest(dll),hash=program_hash(j),segments=j['segments'],
            total=j['total'],elapsed=time.monotonic()-t,report=v,probes=values))
        if save:
            improved(k,v,values)
            assert full
            (OUT/'projects'/(k+'.axis')).write_text(json.dumps(job,ensure_ascii=False,separators=(',',':')),encoding='utf8')
        return v
    finally:a.close()


if __name__=='__main__':
    rejected=[]
    for key in PARTS:
        r=read(PREV/(key+'.json'))
        try:improved(key,r['report'],r['probes'])
        except AssertionError:rejected.append(key)
    print('5.15 controls rejected',rejected)
    assert tuple(rejected)==PARTS
