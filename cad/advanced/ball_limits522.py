"""Necessary ball clearance near the planar deck and planar keyway end.
No contact mesh, grid value or tolerance is changed by this diagnostic.
"""
import FreeCAD,Part,math
from verify_axis522 import PREV,OUT,ROOT,folder,read,digest,json_save

def main():
    old=read(PREV/'impeller.json')
    model=folder('impeller')/'impeller.step'
    assert digest(model)==old['step']['step']
    probe=read(ROOT/'reports/precision/step/impeller.json')
    obj=Part.read(str(model))
    limit=old['setup']['tolerance']['left_mm']
    answer=[]
    for i,(row,d) in enumerate(zip(probe['rows'],old['probes']),1):
        if not (d is not None and d>limit and row[0] in (5,15)): continue
        face,x,y,z,u,v,w=row
        assert face==5 and abs(y-10.3)<.001 and abs(v+1)<.00001 or face==15 and z==-32. and w==1.
        point=FreeCAD.Vector(x,y,z+39.)
        axis=FreeCAD.Vector(u,v,w)
        for tool in old['setup']['tools']:
            if not tool['ball']:continue
            r=tool['diameter']/2
            c0=point+axis*r
            vertex=Part.Vertex(c0)
            contact=[]
            for k,f in enumerate(obj.Faces,1):
                if k==face:continue
                a,pts,_=f.distToShape(vertex)
                if a<r:contact.append((a,k,pts[0][0]))
            if not contact:continue
            dist,wall,b=min(contact,key=lambda x:x[0])
            # The backing half-space implies n.(c-p)>=r. A ball reaching
            # p+h*n must then have |c-c0|^2<=2*r*h-h^2. An actual other
            # surface point b with |b-c0|+|c-c0|<r rules that out.
            shift=math.sqrt(2*r*limit-limit*limit)
            lower=r-math.sqrt(max(0.,r*r-(r-dist)**2))
            answer.append(dict(probe=i,face=face,wall=wall,point=[x,y,z],unit=[u,v,w],
                tool=tool['id'],r=r,dist=dist,witness=[b.x,b.y,b.z-39.],
                shift=shift,lower=lower,blocked=dist+shift<r-1e-6))
    assert len(answer)==8
    print([(d['probe'],d['tool'],round(d['lower'],5),d['blocked']) for d in answer])
    json_save(OUT/'ball-limits.json',dict(step=probe['step'],limit=limit,tests=answer))
if __name__=='__main__':main()
