"""Offline wall-finishing search within the chosen cutter inventory.
Generate each contour again, then evaluate the resulting NC with the release
engine. This prints a recommendation without installing a program.
"""
import FreeCAD
import argparse
from plan_axis520 import LEVELS, OUT, PREV, Replay, perimeters, evaluate, read, source, json_save
from verify_axis520 import DLL, digest
from select_axis520 import NAMES, shortlist
from rebuild_axis520 import WALLS, candidate

def variants(k,a,extra_tools):
    yield NAMES[k],candidate(k,a)
    def walls(depths):
        return perimeters(k,source(k),depths,margin=.00014,delta=0.,sample=.00004)
    if k in ('barrel','gear'):
        yield 'front',walls(([],LEVELS[k][1]))
        if k=='barrel':
            yield 'shallow',walls(([],LEVELS[k][1][:4]))
        else:
            yield 'deep',walls((WALLS[k][0],LEVELS[k][1]+[(7,26.)]))
        # Include the full rear path to exercise the support interlock.
        yield 'rear_extended',perimeters(k,source(k))
    elif k=='rocker':
        yield 'few_levels',perimeters(k,source(k))
    elif k=='yoke':
        yield 'shallow',walls((LEVELS[k][0],[(7,h-.0072) for h in (48.,67.,73.)]))
    elif k=='impeller':
        for diameter in sorted(set(extra_tools)):
            job=source(k)
            job['setup']['tools'].append(dict(job['setup']['tools'][1],id=8,
                diameter=diameter,flute=34.,length=41.,holder=18.,teeth=2))
            yield f'T8-D{diameter:g}',perimeters(k,job,margin=.00014,delta=0.,sample=.00004)

def search(k,extra_tools,max_seconds):
    prior=read(PREV/f'{k}.json')
    a=Replay(DLL)
    try:
        trials={}
        blocked={}
        for name,j in variants(k,a,extra_tools):
            trials[name]=evaluate(k,j,a,'scan-'+name,blocked)
    finally:a.close()
    order=shortlist(prior,trials,max_seconds)
    chosen=order[0] if order else None
    ref=read(OUT/f'{k}.json')
    assert ref['engine']==digest(DLL)
    same=chosen is not None and trials[chosen]['hash']==ref['hash']
    note=dict(key=k,engine=ref['engine'],max_seconds=max_seconds,selected=chosen,order=order,
        trials=trials,release_match=same)
    if blocked:note['blocked']={name.removeprefix('scan-'):alarm for name,alarm in blocked.items()}
    json_save(OUT/f'search-{k}.json',note)
    print(k,'selected',chosen,'matches release',same,flush=True)

if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('keys',nargs='*')
    parser.add_argument('--max-minutes',type=float)
    parser.add_argument('--extra-impeller-diameter',action='append',default=[],type=float)
    opt=parser.parse_args()
    for k in opt.keys or NAMES:
        if k not in NAMES:parser.error('unknown part '+k)
        search(k,opt.extra_impeller_diameter,None if opt.max_minutes is None else opt.max_minutes*60)
