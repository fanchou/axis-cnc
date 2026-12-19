"""Gauge the analytic R13 cut, including the two lateral extremum rays, without borrowing STL normals."""
import FreeCAD
import math
from verify_axis522 import OUT, DLL, Replay, project, read, json_save, digest, program_hash, png, frame

def gauge():
    r=read(OUT/'bowl.json')
    assert digest(DLL)==r['engine']
    side=r['report']['lateral']
    # CAD sphere center relative to the top-center stock datum.
    center=(1.5,0.,9.)
    def normal(q):
        vec=[p-c for p,c in zip(q,center)]
        length=math.sqrt(sum(u*u for u in vec))
        n=[-u/length for u in vec]
        p=[c-13.*u for c,u in zip(center,n)]
        assert p[2]<=.00001
        return p+n
    pts=[normal(side[k]['left_at']) for k in 'xy']
    for i in range(4094):
        # Equal-area strata, golden angle, avoiding the trimmed boundary.
        a=i*math.pi*(3.-math.sqrt(5.))
        h=13.-4.*(i+.5)/4094.
        radius=math.sqrt(169.-h*h)
        pts.append(normal([1.5+radius*math.cos(a),radius*math.sin(a),9.-h]))
    a=Replay(DLL)
    try:
        j=a(op='load',**read(project('bowl')))
        assert program_hash(j)==r['hash']
        pk=r['report']['rotary']['peak']
        run=next(row for row in j['timeline']['runs'] if row[4:6]==[3,1] and row[0]<=pk['start'] and row[1]>=pk['end'])
        for i,s in enumerate(r['timeline']['sample']):
            img,state,ms=frame(a,768,512,s['t'],4|64,.48,.43,1.32)
            assert state[:5]==s['xyzac'] and abs(state[16]-s['removed'])<1e-6
            png(OUT/f'contact-{i}.png',768,512,img[:512].tobytes())
        raw=a(op='normal_probes',points=pts)
        assert len(raw)==4096
        known=[x for x in raw if x is not None]
        limits=r['setup']['tolerance']
        result=dict(engine=r['engine'],hash=r['hash'],run=run,left_mm=max(known+[0.]),over_mm=-min(known+[0.]),
            high=sum(x>limits['left_mm'] for x in known),deep=sum(x< -limits['over_mm'] for x in known),
            unresolved=4096-len(known),radial_at_xy_peaks=raw[:2],points=len(pts),center=center,radius=13.)
        print(result)
        result['samples']=[p+[x] for p,x in zip(pts,raw)]
        json_save(OUT/'bowl-radial.json',result)
    finally:a.close()
if __name__=='__main__':gauge()
