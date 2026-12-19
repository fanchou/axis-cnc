"""Build a small, signature-bound NC edit list. Never bake terminal stock into the app."""
import FreeCAD
import sys,json,shutil
from check_finish516 import PREV,OUT,ROOT,WORK,ENGINE,project,PARTS,read,Replay,digest,program_hash
from verify_axis515 import PARTS as LIBRARY,EXTRA
from finish516 import (gear_edges,gear_bevel,key_slot,yoke_deck,yoke_sides,yoke_crown,
    yoke_root,prepend,rear_relief,barrel_chamfers,barrel_groove)
from hub516 import starting,impeller_hub
from solid_cam import fingerprint

PROJECTS=OUT/'projects'
PATCH=ROOT/'cad/advanced/process516'


def generate(k):
    j=project(k)
    if k=='gear':return gear_edges(gear_bevel(key_slot(j,k)))
    if k=='yoke':return prepend(j,'\n'.join([yoke_deck(j),yoke_sides(j),yoke_crown(j),yoke_root(j)]))
    if k=='barrel':
        j=rear_relief(key_slot(j,k),k)
        return prepend(j,barrel_chamfers(j)+'\n'+barrel_groove(j))
    if k=='impeller':return impeller_hub(starting())
    raise ValueError(k)


def patch(k,old,new):
    assert old.isascii() and new.isascii()
    # Offsets always refer to unmodified 5.15 bytes. The gear reuses pocket
    # 8 for keyway finishing. Barrel reuses pocket 3 for both Ø7.6 cuts.
    insert=old.index('AXIS_FLIP_X')
    end=old.index('(AXIS REST BALL T8)') if k=='gear' else len(old.rstrip())-3
    base=old[insert:end]
    changes=[]
    if k=='barrel':
        p=old.index('T2 M6\n')
        assert old.count('T2 M6\n')==1 and insert<p<end
        changes.append([p,p+2,'T3'])
        base=base.replace('T2 M6\n','T3 M6\n')
    pivot=new.index('AXIS_FLIP_X')
    assert new[:insert]==old[:insert] and new[pivot:].startswith(base)
    changes.insert(0,[insert,insert,new[insert:pivot]])
    changes.append([end,len(old),new[pivot+len(base):]])
    result=old
    for a,b,text in reversed(changes):result=result[:a]+text+result[b:]
    assert result==new
    return dict(source=fingerprint(old.encode()),edits=changes)


def write(file,doc):
    file.write_text(json.dumps(doc,ensure_ascii=False,separators=(',',':')),encoding='utf8',newline='\n')


def main(regenerate):
    PATCH.mkdir(exist_ok=True)
    PROJECTS.mkdir(exist_ok=True,parents=True)
    for sub in ('import','probes'):
        shutil.copytree(PREV/sub,OUT/sub,dirs_exist_ok=True)
    for k in [*LIBRARY,*EXTRA]:
        file=PROJECTS/(k+'.axis')
        if k not in PARTS:
            shutil.copyfile(PREV/'projects'/file.name,file)
            continue
        old=project(k)
        j=generate(k) if regenerate or not file.exists() else read(file)
        assert j['geometry']==old['geometry']
        a=Replay(ENGINE)
        try:
            parsed=a(op='load',**j)
            j['setup']=parsed['setup']
            assert dict(j['setup'],tools=old['setup']['tools'])==old['setup']
            assert parsed['code']==j['code']
            trial=WORK/(k+('-hub.json' if k=='impeller' else '-full.json'))
            if trial.exists():assert program_hash(parsed)==read(trial)['hash']
        finally:a.close()
        delta=patch(k,old['code'],j['code'])
        write(PATCH/(k+'.json'),dict(delta,tools=j['setup']['tools']))
        write(file,j)
        print(k,len(j['code']),len(j['setup']['tools']),flush=True)


if __name__=='__main__':main('--regenerate' in sys.argv)
