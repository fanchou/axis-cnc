"""Construct trimmed tensor-product CAD faces and stitch the one-piece blossom."""
import FreeCAD as App
import Part
from design import *
from FreeCAD import Vector

def knots(t):
    a,b=np.unique(t,return_counts=True)
    return a.tolist(),b.tolist()

def surface(points,us,vs):
    a=make_interp_spline(us,points,k=3,axis=0)
    b=make_interp_spline(vs,a.c,k=3,axis=1)
    # Boundaries carry the extremal Jacobian for a ruled XY map. Sample
    # their actual interpolated derivatives, including the end knots.
    for end in (0.,1.):
        t=np.linspace(0.,1.,4097)
        col=make_interp_spline(vs,a(end),k=3)
        along=col(t,nu=1)
        radial=make_interp_spline(vs,a(end,nu=1),k=3)(t)
        det=radial[:,0]*along[:,1]-radial[:,1]*along[:,0]
        assert det.min()>40.,det.min()
    ku,mu=knots(a.t)
    kv,mv=knots(b.t)
    s=Part.BSplineSurface()
    s.buildFromPolesMultsKnots([[Vector(*p) for p in row] for row in b.c.transpose((1,0,2))],
                               mu,mv,ku,kv,False,False,3,3)
    return s

def pieces(patch,split,reversed_face):
    for a,b in zip(split,split[1:]):
        for c,d in zip(split,split[1:]):
            p=patch.copy()
            p.segment(float(a),float(b),float(c),float(d))
            f=p.toShape()
            if reversed_face:f.reverse()
            yield f

def build():
    OUT.mkdir(parents=True,exist_ok=True)
    CACHE.mkdir(parents=True,exist_ok=True)
    field=Field()
    # All adjoining patch boundaries share the same sample parameters.
    vs=np.linspace(0,1,145)
    split=np.linspace(0,1,5)
    faces=[]
    print('Petal peak',field.peak,'rise',field.shift,flush=True)
    for i in range(9):
        us=np.linspace(0,1,113) if i<6 else vs
        u,v=np.meshgrid(us,vs,indexing='ij')
        x,y=coords(i,u,v)
        hi=field.top(x,y)
        lo=bottom(x,y)
        front=surface(np.stack((x,y,hi),axis=2),us,vs)
        back=surface(np.stack((x,y,lo),axis=2),us,vs)
        faces.extend(pieces(front,split,False))
        faces.extend(pieces(back,split,True))
        if i<6:
            for a,b in zip(split,split[1:]):
                e0=back.uIso(1.).toShape(float(a),float(b))
                e1=front.uIso(1.).toShape(float(a),float(b))
                faces.extend(Part.makeRuledSurface(e0,e1).Faces)
        print('sector',i,len(faces),flush=True)
    assert all(f.isValid() for f in faces)
    sh=Part.makeCompound(faces)
    sh.sewShape()
    print('Shells',len(sh.Shells),sh.isClosed(),len(sh.Faces),flush=True)
    assert len(sh.Shells)==1 and sh.isClosed()
    solid=Part.makeSolid(sh.Shells[0])
    if solid.Volume<0:solid.reverse()
    print('Solid',solid.Volume,solid.isValid(),flush=True)
    assert solid.isValid()
    doc=App.newDocument('Rose')
    design=doc.addObject('Part::Feature','SinglePieceRose')
    design.Label='初绽 · 整料黄铜玫瑰'
    design.Shape=solid
    design.addProperty('App::PropertyString','MaterialNote','Design')
    design.MaterialNote='Brass / 黄铜 · 单一实体'
    doc.recompute()
    doc.saveAs(str(OUT/'rose.FCStd'))
    solid.exportStep(str(OUT/'rose.step'))
    App.closeDocument(doc.Name)
    step=Part.read(str(OUT/'rose.step'))
    print('STEP',len(step.Solids),step.isValid(),step.Volume,flush=True)
    assert step.isValid() and step.isClosed() and len(step.Solids)==1
    assert abs(step.Volume-solid.Volume)<.01
    save(OUT/'brep.json',dict(solids=len(step.Solids),closed=True,faces=len(step.Faces),nominal_mm3=solid.Volume,
                         step_mm3=step.Volume,step_sha256=sha(OUT/'rose.step'),peak_xy=field.peak.tolist()))
if __name__=='__main__':build()
