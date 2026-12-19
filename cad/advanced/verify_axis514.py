"""Run the 5.14 tool paths, compare physical stock and re-probe the STEP surfaces."""
import FreeCAD
import Part
import json
import sys
import subprocess
import tempfile
from pathlib import Path
import numpy as np
from inspect_rocker_roots import BOSSES, CAD, measure, stats
from verify_axis513 import (ROOT, Replay, OUT as PRIOR, DLL as PREV, read, json_save, digest, png,
                            program_hash, PARTS, STAGE, frame)
from verify_axis512 import mesh

APP=ROOT/'build/AXIS-CNC-v5.14.0'
DLL=APP/'cnc_engine.dll'
OUT=ROOT/'reports/axis514'
BASE=ROOT/'reports/axis510/after'


def record(a,job,key):
    v=a(op='verify')
    assert not v['alarm'] and abs(v['time']-job['total'])<.001
    assert v['solid']['available'] and v['solid']['deep']==0
    p=OUT/(key+'.stl')
    x=a(op='export',path=str(p),time=job['total'])
    assert not x['surface']
    sha=digest(p)
    if key!='rocker':
        p.unlink()
    return dict(code=program_hash(job),segments=job['segments'],time=job['total'],
                removed=v['removed'],left=v['solid']['residual_mm3'],deep=v['solid']['deep'],
                missing=v['solid']['missing_mm3'],support=v['support'],high=v['solid']['high'],
                raw=sha,triangles=x['triangles'],tools=v['process']['tools']),v


def regress():
    rows={}
    for k in PARTS:
        if k=='rocker':continue
        a=Replay(DLL)
        try:
            ref=read(BASE/(k+'.json'))
            j=a(op='workpiece',key=k)
            now,v=record(a,j,k)
            assert now['code']==ref['code_hash'] and now['raw']==ref['export']['sha256']
            assert v['solid']==ref['base']['solid'] and v['support']==ref['base']['support']
            assert abs(v['removed']-ref['base']['removed'])<.0001
            pic,state,_=frame(a,896,648,j['total'],32,*PARTS[k])
            assert abs(state[16]-v['removed'])<.0001
            print(k,now['segments'],now['raw'][:12],round(now['left'],4),flush=True)
            rows[k]=now
        finally:a.close()
    json_save(OUT/'others.json',dict(engine=digest(DLL),cases=rows))


def shot(a,j,name):
    for flag in (0,STAGE,2*STAGE,3*STAGE,4*STAGE):
        pic,state,_=frame(a,1536,960,j['total'],32|flag,.31,.51,1.38)
    png(OUT/(name+'.png'),1536,960,pic[:960].tobytes())


def probe_rims(a,faces,offset):
    result=[]
    for number in (101,114,2):
        f=faces[number-1]
        assert isinstance(f.Surface,Part.Cone)
        u0,u1,v0,v1=f.ParameterRange
        pts=[]
        for u in np.linspace(u0,u1,120,endpoint=False):
            for k in range(100):
                v=v0+(v1-v0)*(k+.5)/100
                pos=f.valueAt(u,v)
                norm=f.normalAt(u,v)
                assert abs(norm.z-2**-.5)<.00001
                pts.append([*(np.array(list(pos))-offset),*norm])
        result.append(stats(a,pts))
    return result


def radial(a,row):
    x,y=row['center']
    r=row['r']
    # A ray along the radius at each absolute Z avoids the discontinuity in
    # vertical probes at a steep wall. Actual and STEP coordinates share a datum.
    zs=np.linspace(-8.90,-11.999,621)
    nominal=np.maximum(0.,-10.9-zs)
    offsets=a(op='normal_probes',points=[[x+r+dx,y,z,1.,0.,0.] for z,dx in zip(zs,nominal)])
    assert all(z is not None for z in offsets)
    return np.round(np.stack((zs,nominal,nominal+offsets),axis=1),6).tolist()


def inspect():
    ref=read(PRIOR/'boss/measurements.json')
    assert ref['step']==digest(CAD/'rocker.step') and ref['dll']==digest(PREV)
    faces=Part.read(str(CAD/'rocker.step')).Faces
    offset=np.array(ref['offset'])
    result=dict(engine=digest(DLL),previous_engine=digest(PREV),step=ref['step'])
    for name,engine in [('before',PREV),('after',DLL)]:
        a=Replay(engine)
        try:
            job=a(op='workpiece',key='rocker')
            row,v=record(a,job,'rocker' if name=='after' else 'prior')
            shot(a,job,name)
            if name=='before':
                assert row['code']==ref['program'] and row['removed']==ref['removed']
                prior=job['code']
                row['probes']=ref['results']
            else:
                assert job['code'].startswith(prior[:-4]) and job['code'].endswith('M30\n')
                assert job['code']==read(CAD/'cam.json')['code']
                assert row['support']==result['before']['support']
                assert row['left']<result['before']['left'] and row['missing']==0.
                assert row['tools'][-1]['id']==5 and row['tools'][-1]['volume']>0.
                row['probes']=[measure(a,faces,offset,b) for b in BOSSES]
                for probe in row['probes']:
                    for key in ('wall','bevel','flat'):
                        assert probe[key]['left']==probe[key]['gouge']==0
                fine=a(op='refine')
                assert not fine['alarm'] and fine['solid']['deep']==0
                row['fine']=dict(step=fine['solid']['step'],left=fine['solid']['residual_mm3'],
                                 missing=fine['solid']['missing_mm3'],deep=fine['solid']['deep'])
                assert row['fine']['left']<read(BASE/'rocker.json')['fine']['solid']['residual_mm3']
                ch=job['changes'][-1]
                assert ch['old']==3 and ch['new']==4
                cuts=[ch['start'],*ch['edges'],ch['end']]
                stations=[a(op='tool_station',time=t) for t in cuts]
                assert len({q['removed'] for q in stations})==1 and not any(q['alarm'] for q in stations)
                row['exchange']=ch
                row['stations']=stations
                row['line_count']=len(job['code'].splitlines())
                row['features']=read(CAD/'cam.json')['boss_finish']
                start_line=len(prior.splitlines())
                row['start']=next(t for line,t in job['lines'] if line>=start_line)
                for t in (job['total'],row['start'],ch['start'],ch['end'],job['total']):
                    _,state,_=frame(a,896,648,t,533)
                    if t==job['total']: assert abs(state[16]-row['removed'])<.0001
                    if t==row['start']: assert abs(state[16]-ref['removed'])<.0001
                project=dict(setup=job['setup'],code=job['code'],geometry=a(op='geometry'))
                file=OUT/'rocker.axis'
                file.write_text(json.dumps(project,separators=(',',':'),ensure_ascii=False),encoding='utf8')
                j=a(op='load',**read(file))
                assert program_hash(j)==row['code'] and a(op='verify')['solid']==v['solid']
            row['rims']=probe_rims(a,faces,offset)
            if name=='after':
                assert all(s['gouge']==s['left']==0 for s in row['rims'])
            row['radial']=[radial(a,p) for p in row['probes']]
            print(name,row['left'],row['removed'],[round(s['high'],5) for s in row['rims']],flush=True)
            result[name]=row
        finally:a.close()
    json_save(OUT/'rocker.json',result)


def external():
    src=APP/'data/flutter_assets/cad/advanced/solid_cam.py'
    assert digest(src)==digest(ROOT/'cad/advanced/solid_cam.py')
    items={}
    for suffix in ('step','stl'):
        with tempfile.TemporaryDirectory(prefix='axis-514-') as out:
            def cli(*args):
                subprocess.run([sys.executable,'-I','-B',str(src),'--out',out,*args],check=True,cwd=out)
            cli('--fit',str(CAD/('rocker.'+suffix)))
            folder=Path(out)
            assert read(folder/'fit.json')['boss_count']==3
            cli('--generate','6','2','4','.25','--boss-finish')
            job=read(folder/'cam.json')
            assert len(job['boss_finish'])==3 and not job['boss_skipped']
            assert all('rim_line' in q for q in job['boss_finish'])
            model=folder/'model.stl'
            assert digest(model)==job['sha256']
            a=Replay(DLL)
            try:
                j=a(op='solid_cam',path=str(model),setup=job['setup'],code=job['code'])
                v=a(op='verify')
                assert not v['alarm'] and v['solid']['deep']==0
                mill=v['process']['tools'][-1]
                assert 0<mill['volume']<120
                # Match the datum to the actual import tessellation.
                pts=mesh(model)
                shift=(pts.min((0,1)).astype(float)+pts.max((0,1)))/2
                shift[2]=pts[:,:,2].max()
                del pts
                faces=Part.read(str(CAD/'rocker.step')).Faces
                rows=[measure(a,faces,shift,b) for b in BOSSES]
                for row in rows:
                    for k in ('bevel','flat','wall'):
                        assert row[k]['left']==row[k]['gouge']==0
                items[suffix]=dict(features=job['boss_finish'],segments=j['segments'],
                                   removed=v['removed'],form=mill,probes=rows,
                                   remaining=v['solid']['residual_mm3'],deep=v['solid']['deep'])
                print(suffix,len(rows),mill['volume'],flush=True)
            finally:a.close()
    json_save(OUT/'imports.json',dict(engine=digest(DLL),script=digest(src),imports=items))


if __name__=='__main__':
    OUT.mkdir(parents=True,exist_ok=True)
    tasks={'inspect':inspect,'regress':regress,'external':external}
    for task in sys.argv[1:] or list(tasks):
        tasks[task]()
