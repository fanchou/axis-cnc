"""Camera-matched NC replays for the local HTML viewer, using the shipped DLL."""
import FreeCAD
import sys
from verify_axis516 import (OUT,PREV,DLL,CHANGED,EXTRA,STAGE,VIEWS,read,frame,Replay,
    digest,program_hash,png,json_save)


def render(key,folder):
    a=Replay(DLL)
    try:
        old=folder==PREV
        ref=read(folder/(key+'.json'))
        file=folder/'projects'/(key+'.axis')
        assert digest(file)==ref['project']
        j=a(op='load',**read(file))
        assert program_hash(j)==ref['hash']
        ms=[]
        for n in range(5):
            img,state,t=frame(a,960,660,j['total'],32|n*STAGE,*VIEWS[key])
            assert abs(state[16]-ref['report']['removed'])<.001
            ms.append(round(t,2))
        file=OUT/(key+('-prior' if old else '')+'.png')
        png(file,960,660,img[:660].tobytes())
        rec=dict(source=ref['hash'],pose=VIEWS[key],engine=digest(DLL),file=digest(file),
                 removed=state[16],render_ms=ms)
        json_save(file.with_suffix('.view.json'),rec)
        print(file.name,ms[0],flush=True)
    finally:
        a.close()


if __name__=='__main__':
    for key in sys.argv[1:] or [*CHANGED,*EXTRA]:
        render(key,OUT)
        if key in CHANGED:render(key,PREV)
