"""Check the straight-tool corner model against actual swept stock near the flip."""
import FreeCAD as App
import Part
from math import sqrt
from verify_axis516 import DLL,ROOT,OUT,MODELS,PROJECTS,Replay,read,digest,json_save,program_hash

# Side faces, back wall, T, radial clearance in the final NC.
KEYS={'gear':((6,8),7,8,.001),'barrel':((4,6),5,2,.006),'impeller':((4,6),5,7,.006)}


def corner(d,rad,allowance,limit):
    # Side-wall distance d from a square end. A cylindrical cutter ending
    # one radius + allowance from both walls leaves a quarter of a circle.
    a,b=d-allowance,limit-allowance
    assert a>0 and b>0
    error=allowance+rad-sqrt(max(0.,rad*rad-max(0.,rad-a)**2))
    # Only the larger root is a physical limit (r >= max(a,b)).
    return error,2*(a+b+sqrt(2*a*b))


def audit(k):
    sides,roof,tool,c=KEYS[k]
    ref=read(OUT/(k+'.json'))
    src=read(ROOT/'reports/precision/step'/(k+'.json'))
    file=MODELS/k/(k+'.step')
    assert src['step']==digest(file)==ref['step']['step'] and digest(DLL)==ref['engine']
    solid=Part.read(str(file))
    shift=App.Vector(*src['offset'])
    end=solid.Faces[roof-1].BoundBox.YMax
    half=solid.Faces[sides[0]-1].BoundBox.XMax
    cutter=next(t for t in ref['setup']['tools'] if t['id']==tool)
    radius=cutter['diameter']/2
    lim=ref['setup']['tolerance']['left_mm']
    height=ref['setup']['height']
    zmid=-height/2
    probes=[]
    pts=[]
    for row,val in zip(src['rows'],ref['probes']):
        face=row[0]
        if face not in (*sides,roof) or val is None or val<=lim:continue
        d=half-abs(row[1]+shift.x) if face==roof else end-row[2]-shift.y
        error,dmax=corner(d,radius,c,lim)
        assert abs(error-val)<.00002,(k,row,error,val)
        rec=dict(face=face,xyz=row[1:4],offset=d,predicted=error,actual=val,
                 diameter_bound=dmax,start=len(pts))
        for dz in (-1.,-.25,-.085,-.075,-.04,0.,.04,.075,.085,.25,1.):
            p=[row[1],row[2],zmid+dz]
            assert solid.Faces[face-1].isInside(App.Vector(*p)+shift,1e-6,True)
            pts.append([*p,*row[4:]])
        probes.append(rec)
    assert len(probes)==dict(gear=2,barrel=3,impeller=1)[k]
    result=dict(program=ref['hash'],step=src['step'],diameter=radius*2,tool=tool,clearance=c,
        height=height,limit=lim,probes=probes,points=pts)
    a=Replay(DLL)
    try:
        j=a(op='load',**read(PROJECTS/(k+'.axis')))
        assert program_hash(j)==ref['hash']
        v=a(op='verify')
        assert not v['alarm'] and v['solid']==ref['report']['solid']
        vals=a(op='normal_probes',points=pts)
        assert len(vals)==len(pts)
        for p in probes:
            seq=vals[p['start']:p['start']+11]
            assert all(v is not None for v in seq)
            p.update(low=min(seq),high=max(seq),error=max(abs(q-p['predicted']) for q in seq))
        result.update(measured=vals,max_error=max(p['error'] for p in probes))
        print(k,len(pts),'max model error',result['max_error'],flush=True)
        assert result['max_error']<.0001
        return result
    finally:a.close()


if __name__=='__main__':
    record=dict(engine=digest(DLL),cases={})
    for key in KEYS:
        record['cases'][key]=audit(key)
        json_save(OUT/'keyways.json',record)
