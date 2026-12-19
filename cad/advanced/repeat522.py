"""Recompute each archived CAM decision with the shipped DLL. No staging or program edits."""
from hub522 import D,candidates
from verify_axis522 import OUT,DLL,Replay,project,read,json_save,digest,baseline
from solid_cam import fingerprint
import sys

RECIPES={
    'wall':('',.27,'hub',.003,240),
    'flank':('wall',.27,'flank',.010,225),
    'pivot':('flank',.31,'pivot',.012,220),
    'seam':('pivot',.27,'seam',.002,200),
}

def regenerate(name):
    parent,step,mode,minimum,feed=RECIPES[name]
    a=Replay(DLL)
    try:
        coarse=read(D/(parent+'base.axis'))
        fine=read(D/(parent+'fine.axis'))
        j=a(op='load',**coarse)
        opts=list(candidates(a,j['setup'],9,step,mode))
        choice=a(op='route_plan',options=opts[::-1],fine_blank=fine['geometry']['blank'],feed=feed,min_mm3=minimum)
        ref=read(D/(name+'.json'))
        text=(D/(name+'.nc')).read_text(encoding='ascii')
        assert choice['selected']==ref['selected'] and choice['code']==text
        assert choice['options'][::-1]==ref['options']
        for job,kind in [(coarse,'base'),(fine,'fine')]:
            job['code']=text
            if kind=='fine':job['geometry']={'blank':job['geometry']['blank']}
            a(op='load',**job)
            assert a(op='rest_blank')['blank']==read(D/(name+kind+'.axis'))['geometry']['blank']
        print(name,choice['selected'],len(text),'same NC and two stocks',flush=True)
        return dict(name=name,engine=digest(DLL),tool=choice['selected'],bytes=len(text),digest=digest(D/(name+'.nc')))
    finally:a.close()

def audit():
    jobs=[read(D/(k+'-repeat.json')) for k in RECIPES]
    engine=digest(DLL)
    source=read(baseline('impeller'))['code']
    assert all(x['engine']==engine and digest(D/(x['name']+'.nc'))==x['digest'] for x in jobs)
    text=source[:-4]+''.join((D/(x['name']+'.nc')).read_text(encoding='ascii')[:-4] for x in jobs)+'M30\n'
    assert read(project('impeller'))['code']==text
    assert fingerprint(text.encode())==read(OUT/'selection.json')['program']
    json_save(OUT/'planning-replay.json',dict(stages=jobs,engine=engine,project=digest(project('impeller')),
        byte_identical=True,stock_intervals_identical=True,reversed_tool_order=True))
    print('Matched four decisions, eight stocks and the complete program')
if __name__=='__main__':
    if sys.argv[1:]==['audit']:audit()
    else:
        for name in sys.argv[1:] or RECIPES:
            json_save(D/(name+'-repeat.json'),regenerate(name))
