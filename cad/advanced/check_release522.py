"""Consistency checks across release replay, intact archive, CAD, the rotary probe and frame tests."""
import FreeCAD
from verify_axis522 import DLL, APP, OUT, KEYS, digest, read, json_save, project, folder
from package_axis522 import ARCHIVE, probe_map
from verify_axis522 import PREV, check_selection
import math, zipfile, csv

def check():
    sha=digest(ARCHIVE)
    assert ARCHIVE.with_suffix('.zip.sha256').read_text().split()[0]==sha
    summary=read(OUT/'summary.json')
    unpacked=read(OUT/'package-check.json')
    resize=read(OUT/'resize.json')
    radial=read(OUT/'bowl-radial.json')
    engine=digest(DLL)
    assert all(r['engine']==engine for r in (summary,unpacked,resize,radial))
    assert radial['hash']==resize['hash'] and len(radial['samples'])==radial['points']
    assert all(math.isclose(f['cut_mm3'],summary['frames'][-1]['removed']-summary['frames'][0]['removed'],
        abs_tol=1e-6) for f in resize['windows'])
    rows=summary['cases']
    assert len(rows)==len(KEYS) and {r['key'] for r in rows}==set(unpacked['cases'])==set(KEYS)
    with zipfile.ZipFile(ARCHIVE) as z:
        prefix=APP.name+'/'
        assert z.testzip() is None
        for name,file in (('五轴验收.html',OUT/'index.html'),('cnc.exe',APP/'cnc.exe'),
                          ('cnc_engine.dll',DLL),('data/app.so',APP/'data/app.so')):
            assert z.read(prefix+name)==file.read_bytes()
        for r in rows:
            k=r['key']
            original=read(OUT/(k+'.json'))
            replay=unpacked['cases'][k]
            v=original['report']
            assert original['engine']==engine and r['hash']==original['hash']==replay['program']
            assert not v['alarm'] and not replay['alarm'] and v['qualified']==r['ok']==replay['qualified']
            assert replay['removed']==v['removed'] and replay['residual']==r['left']==v['solid']['residual_mm3']
            assert v['rotary']['engaged_segments']==r['engaged']<=r['joint']
            assert replay['rotary'][2]==r['rotation'] and replay['rotary'][3]==r['seconds']
            assert z.read(prefix+'试切工程/'+r['name']+'.axis')==project(k).read_bytes()
            assert z.read(prefix+'CAD/'+r['name']+'.step')==(folder(k)/(k+'.step')).read_bytes()
        assert z.read(prefix+'验收数据/STEP-probes.csv')==(OUT/'STEP-probes.csv').read_bytes()
    with (OUT/'STEP-probes.csv').open(encoding='utf-8-sig',newline='') as f:
        records=list(csv.reader(f))[1:]
    expected=[]
    for r in rows:
        k=r['key']
        pts=probe_map(k,read(OUT/(k+'.json')),read(PREV/(k+'.json')))
        expected.extend([str(v) if v is not None else '' for v in p] for p in pts)
    assert records==expected
    result=dict(version='5.22.0+27',archive_sha256=sha,engine=engine,exe=digest(APP/'cnc.exe'),
        cases=len(rows),qualified=[r['key'] for r in rows if r['ok']],pending=[r['key'] for r in rows if not r['ok']],
        with_rotation=[r['key'] for r in rows if r['rotation']>0],with_joint_cut=[r['key'] for r in rows if r['engaged']>0],
        totals={k:sum(r[k] for r in rows) for k in ('segments','joint','engaged','points','high','deep','unknown')})
    changed=[r for r in rows if r['hash']!=r['before']['hash']]
    assert len(changed)==1 and changed[0]['key']=='impeller' and sum(r['before']['ok'] for r in rows)==5
    assert all(r['delta']<0 and r['fine']<r['before']['fine'] and r['missing']<=r['before']['missing']+1.e-6 for r in changed)
    assert all(r['high']+r['deep']<=r['before']['step'] and r['unknown']<=r['before']['unknown'] for r in rows)
    assert all(not r['before']['ok'] or r['ok'] for r in rows)
    assert radial['high']==radial['deep']==radial['unresolved']==0
    result.update(newly_qualified=[r['key'] for r in changed if r['ok']],
        before_left=sum(r['before']['left'] for r in changed),after_left=sum(r['left'] for r in changed),
        before_missing=sum(r['before']['missing'] for r in changed),after_missing=sum(r['missing'] for r in changed))
    assert result['newly_qualified']==[] and len(result['qualified'])==5
    trial=read(OUT/'impeller.json')
    old=read(PREV/'impeller.json')
    z=summary['zones']
    feed=summary['feed']
    assert trial['hash']==z['after']['program'] and old['hash']==z['before']['program']
    assert z['after']['rings'][1]<.25*z['before']['rings'][1]
    assert z['after']['floor_mm3']<=z['before']['floor_mm3']
    routing=trial['report']['routing']
    assert summary['routing']==routing and routing['sweep']['passed']
    assert routing['sweep']['blocked']==0 and routing['joint_cuts']>0 and routing['joint_removed']>0
    check_selection(routing['stages'])
    assert abs(routing['removed']-(result['before_left']-result['after_left']))<.0001
    assert trial['report']['process']['flex_um']==feed['after_um']<50.
    assert trial['step']['high']<old['step']['high'] and trial['step']['unresolved']<old['step']['unresolved']
    result['impeller']=dict(before_step_high=old['step']['high'],after_step_high=trial['step']['high'],
        before_minutes=old['total']/60,after_minutes=trial['total']/60,peak_flex_um=feed['after_um'],
        before_floor=z['before']['floor_mm3'],after_floor=z['after']['floor_mm3'],
        before_r15_19=z['before']['rings'][1],after_r15_19=z['after']['rings'][1],
        routing=routing['sweep'],actual_joint_mm3=routing['joint_removed'])
    for field in ('zones','selection','deck','resize','hub-before','hub-after','engagement','ball-limits','selector-check'):
        with zipfile.ZipFile(ARCHIVE) as zf:
            assert zf.read(prefix+'验收数据/'+field+'.json')==(OUT/(field+'.json')).read_bytes()
    json_save(OUT/'verification.json',result)
    print(result)
if __name__=='__main__':check()
