"""Verify every packaged byte and the provenance of the ten measured comparisons."""
import FreeCAD
import zipfile,hashlib
from verify_axis516 import (ROOT,DLL,OUT,PREV,read,digest,CHANGED,EXTRA,PARTS,improved)


def main():
    app=DLL.parent
    archive=app.with_name(app.name+'.zip')
    proof=read(OUT/'package-check.json')
    summary=read(OUT/'summary.json')
    assert proof['zip']==digest(archive)
    assert proof['engine']==summary['engine']==digest(DLL)
    assert proof['crc'] and summary['version']=='5.16.0'
    keys={*PARTS,*EXTRA}
    assert {q['key'] for q in summary['cases']}==keys==set(proof['replayed_from_zip'])
    with zipfile.ZipFile(archive) as z:
        paths=[f for f in app.rglob('*') if f.is_file() and 'log' not in f.relative_to(app).parts]
        assert len(paths)==len(z.infolist())==proof['files']
        for file in paths:
            with z.open(file.relative_to(app.parent).as_posix()) as raw:
                assert hashlib.file_digest(raw,'sha256').hexdigest()==digest(file),file
    assert digest(app/'十件试切报告.html')==digest(OUT/'index.html')
    for q in summary['cases']:
        k=q['key']
        old=read(PREV/(k+'.json'))
        new=read(OUT/(k+'.json'))
        zipresult=proof['replayed_from_zip'][k]
        assert q['nc']==new['hash'] and q['previous']['hash']==old['hash']
        assert new['engine']==proof['engine'] and new['project']==q['project']
        assert old['step']['step']==new['step']['step'] and old['step']['mesh']==new['step']['mesh']
        assert old['setup']==dict(new['setup'],tools=old['setup']['tools'])
        assert q['after']==zipresult['residual_mm3']==new['report']['solid']['residual_mm3']
        assert not zipresult['alarm'] and zipresult['segments']==new['segments']
        if k in CHANGED:
            improved(k,new['report'],new['probes'])
        else:
            assert new['project']==old['project'] and new['probes']==old['probes']
            for field in ('solid','normal','adaptive'):
                assert old['report'][field]==new['report'][field]
            assert dict(old['report']['lateral'],ms=0)==dict(new['report']['lateral'],ms=0)
            assert old['report']['refine']['solid']==new['report']['refine']['solid']
        print(k,zipresult['check'],new['segments'],q['step']['high'],q['step']['unresolved'],q['ok'])
    print(proof['files'],'files',proof['bytes'],'bytes',proof['zip'])


if __name__=='__main__':main()
