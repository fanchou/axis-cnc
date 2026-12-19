"""Stage a screened NC patch against the exact 5.20 program."""
from impeller521 import *
from solid_cam import fingerprint
from verify_axis520 import KEYS
import shutil
OUT=ROOT/'reports/axis521'
PATCH=ROOT/'cad/advanced/process521'

def encode(source,nc):
    # Only feed words can differ upstream of the recomputed wall passes.
    marker='(CAD WALL FINISH A)'
    assert nc.isascii() and source.isascii()
    i,j=source.index(marker),nc.index(marker)
    before=source[:i].splitlines(keepends=True)
    after=nc[:j].splitlines(keepends=True)
    assert len(before)==len(after)
    pos=0
    edits=[]
    for a,b in zip(before,after):
        if a!=b:edits.append([pos,pos+len(a),b])
        pos+=len(a)
    edits.append([i,len(source),nc[j:]])
    return edits

def stage(label):
    PATCH.mkdir(exist_ok=True)
    dest=OUT/'projects'
    dest.mkdir(exist_ok=True,parents=True)
    for k in KEYS:
        if k!=KEY and not (dest/(k+'.axis')).exists():shutil.copyfile(old(k),dest/(k+'.axis'))
    plan=read(WORK/(label+'-feed.axis'))
    origin=read(old(KEY))
    assert origin['geometry']==plan['geometry']
    assert dict(plan['setup'],tools=origin['setup']['tools'])==origin['setup']
    test=read(WORK/(label+'.json'))
    z=test['report']['solid']
    assert z['missing_mm3']==0 and z['residual_mm3']<1600.
    assert test['high']<=PREVIOUS['step']['high'] and test['deep']==0 and test['unknown']<=PREVIOUS['step']['unresolved']
    retime=read(WORK/(label+'-feed.json'))
    assert retime['after_um']<=48.
    data=dict(source=fingerprint(origin['code'].encode()),tools=plan['setup']['tools'],edits=encode(origin['code'],plan['code']))
    write(PATCH/'impeller.json',data)
    write(dest/'impeller.axis',plan)
    json_save(OUT/'feed.json',dict(retime,label=label,unadjusted_hash=test['hash']))
    print('Staged',label,len(data['edits']),len(plan['code']))

if __name__=='__main__':stage(sys.argv[1])
