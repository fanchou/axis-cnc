"""Stage ONLY generated tool paths. Final inspection always starts from solid stock."""
from hub522 import *
from solid_cam import fingerprint
from verify_axis521 import KEYS, program_hash, folder, digest
from plan_axis516 import write
import shutil

OUT=ROOT/'reports/axis522'
PATCH=ROOT/'cad/advanced/process522'

def seed():
    D.mkdir(exist_ok=True,parents=True)
    a=Replay(ROOT/'build/AXIS-CNC-v5.22.0/cnc_engine.dll')
    try:
        j=read(project('impeller'))
        ref=read(PREV/'impeller.json')
        assert digest(project('impeller'))==ref['project']
        model=folder('impeller')
        assert digest(model/'impeller.step')==ref['step']['step']
        assert digest(model/'impeller.stl')==ref['step']['mesh']
        assert program_hash(a(op='load',**j))==ref['hash']
        for mode in ('base','fine'):
            item=read(project('impeller'))
            snap=a(op='rest_blank',fine=mode=='fine')
            item['geometry']['blank']=snap['blank']
            if mode=='fine':item['geometry']={'blank':snap['blank']}
            item['setup']['pitch']=snap['pitch']
            item['code']='G0 Z26\nG0 Z25\nM30\n'
            json_save(D/(mode+'.axis'),item)
    finally:a.close()

def stage(names):
    PATCH.mkdir(exist_ok=True)
    dest=OUT/'projects'
    dest.mkdir(exist_ok=True,parents=True)
    for k in KEYS:
        if k!='impeller':shutil.copyfile(project(k),dest/(k+'.axis'))
    j=read(project('impeller'))
    orig=j['code']
    assert orig.endswith('M30\n') and orig.isascii()
    suffix=''
    stages=[]
    for name in names:
        trial=read(D/(name+'.json'))
        best=next(i for i in trial['options'] if i['tool']==trial['selected'])
        assert best['sweep']['passed'] and not best['reject'] and min(best['removed'])>0
        assert max(best['flex_um'])<=48.
        assert min(best['removed'])==max(min(i['removed']) for i in trial['options'] if not i['reject'])
        text=(D/(name+'.nc')).read_text(encoding='ascii')
        assert text.endswith('M30\n') and text.startswith('(HUB REST T%d)'%best['tool'])
        suffix+=text[:-4]
        stages.append(dict(trial,name=name))
    suffix+='M30\n'
    j['code']=orig[:-4]+suffix
    write(dest/'impeller.axis',j)
    patch=dict(source=fingerprint(orig.encode()),edits=[[len(orig)-4,len(orig),suffix]],tools=j['setup']['tools'])
    write(PATCH/'impeller.json',patch)
    evidence=dict(program=fingerprint(j['code'].encode()),setup=j['setup'],stages=stages)
    write(PATCH/'selection.json',evidence)
    json_save(OUT/'selection.json',evidence)
    if (D/'deck.json').exists():json_save(OUT/'deck.json',read(D/'deck.json'))
    print('program',len(j['code']),len(j['code'].splitlines()),[s['selected'] for s in stages])
if __name__=='__main__':
    if sys.argv[1:] == ['seed']:seed()
    else:stage(sys.argv[1:])
