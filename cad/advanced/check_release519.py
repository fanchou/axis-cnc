"""Consistency checks across release replay, intact archive, CAD, the rotary probe and frame tests."""
import FreeCAD
from verify_axis519 import DLL, APP, OUT, KEYS, digest, read, json_save, project, folder
from package_axis519 import ARCHIVE
import math, zipfile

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
            assert not v['alarm'] and not replay['alarm'] and v['qualified']==r['ok']
            assert replay['removed']==v['removed'] and replay['residual']==r['left']==v['solid']['residual_mm3']
            assert v['rotary']['engaged_segments']==r['engaged']<=r['joint']
            assert replay['rotary'][2]==r['rotation'] and replay['rotary'][3]==r['seconds']
            assert z.read(prefix+'试切工程/'+r['name']+'.axis')==project(k).read_bytes()
            assert z.read(prefix+'CAD/'+r['name']+'.step')==(folder(k)/(k+'.step')).read_bytes()
    result=dict(version='5.19.0+24',archive_sha256=sha,engine=engine,exe=digest(APP/'cnc.exe'),
        cases=len(rows),qualified=[r['key'] for r in rows if r['ok']],pending=[r['key'] for r in rows if not r['ok']],
        with_rotation=[r['key'] for r in rows if r['rotation']>0],with_joint_cut=[r['key'] for r in rows if r['engaged']>0],
        totals={k:sum(r[k] for r in rows) for k in ('segments','joint','engaged','points','high','deep','unknown')})
    json_save(OUT/'verification.json',result)
    print(result)
if __name__=='__main__':check()
