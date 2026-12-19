"""Screen real NC candidate trials without trading missing stock for lower residual."""
from plan_axis520 import *
NAMES={'rocker':'edge0','gear':'edge1','barrel':'edge1','yoke':'trial','impeller':'trial','rose':'surface'}

def shortlist(prior,trials,max_seconds=None):
    """Eligibility is separate from ranking. Only completed replays may compete."""
    def eligible(n):
        return bool(n and n['gain']>0 and n['extra_missing']<=1e-6 and n['deep']==0 and
            n['high']<=prior['report']['solid']['high'] and n['normal']['deep']==0 and
            n['normal']['high']<=prior['report']['normal']['high'] and
            n['step_high']<=prior['step']['high'] and n['step_unresolved']<=prior['step']['unresolved'] and
            n['over_step']<=prior['setup']['tolerance']['over_mm'] and
            (max_seconds is None or n['total']<=max_seconds))
    return sorted((name for name,n in trials.items() if eligible(n)),
        key=lambda name:(-trials[name]['gain'],trials[name]['total'],name))

def rose_patch(j):
    old=source('rose')
    pieces=old['code'].splitlines(True)
    new=j['code'].splitlines(True)
    assert len(pieces)==len(new)
    edits=[]
    for op in read(folder('rose')/'cam.json')['operations']:
        start,end=op['start']-1,op['end']
        if pieces[start:end]!=new[start:end]:
            edits.append([sum(map(len,pieces[:start])),sum(map(len,pieces[:end])),''.join(new[start:end])])
    return dict(source=fingerprint(old['code'].encode()),edits=edits,tools=j['setup']['tools'])

def choose(key,label):
    path=WORK/f'{key}-{label}.axis'
    note=read(path.with_suffix('.json'))
    prior=read(PREV/f'{key}.json')
    if shortlist(prior,{label:note})!=[label]:
        raise ValueError(f'{key}/{label} 未通过余料、缺料和法向抽检')
    j=read(path)
    old=source(key)
    assert dict(j['setup'],tools=old['setup']['tools'])==old['setup'] and j['geometry']==old['geometry']
    assert note['hash']==program_hash(j)
    changes=rose_patch(j) if key=='rose' else patch(key,j)
    nc=old['code']
    for a,b,v in reversed(changes['edits']):nc=nc[:a]+v+nc[b:]
    assert nc==j['code']
    write(PATCH/f'{key}.json',changes)
    shutil.copyfile(path,PROJECTS/path.with_name(key+'.axis').name)
    print(key,len(changes['edits']),len(nc),round(note['gain'],5))

if __name__=='__main__':
    PATCH.mkdir(exist_ok=True)
    PROJECTS.mkdir(exist_ok=True,parents=True)
    for key in FIXED:shutil.copyfile(original(key),PROJECTS/(key+'.axis'))
    for k,label in NAMES.items():choose(k,label)
