"""Separate, optional soft nest concept for setup 2. Same frame as the flower.
The AXIS fixture model remains a flat bonded support, not this nest.
"""
import FreeCAD as App
import Part
from solid import surface,Vector
from design import *
from compare import columns
from scipy.interpolate import NdBSpline

def seat(x,y):
    r=np.hypot(x,y)
    z=bottom(x,y)-.18*(1-np.exp(-(np.maximum(r-4.5,0)/1.43)**6))
    # Round the transition to a flat deck at Z8.
    t=np.clip(z-7.5,0.,1.)
    return np.where(z<7.5,z,7.5+t-.5*t*t)

def build():
    u=np.linspace(0,1,225)
    x,y=np.meshgrid(52*u-26,52*u-26,indexing='ij')
    z=seat(x,y)
    assert np.all(z[[0,-1],:]==8) and np.all(z[:,[0,-1]]==8)
    centre=surface(np.stack((x,y,z),axis=-1),u,u).toShape()
    base=Part.makeBox(80,80,17,Vector(-40,-40,-9))
    lips=[f for f in base.Faces if f.CenterOfMass.z<7.99]
    top=next(f for f in base.Faces if f.CenterOfMass.z>7.99)
    opening=Part.makePlane(52,52,Vector(-26,-26,8))
    frame=top.cut(opening)
    sh=Part.makeCompound(lips+list(frame.Faces)+[centre])
    sh.sewShape()
    assert len(sh.Shells)==1 and sh.isClosed()
    support=Part.makeSolid(sh.Shells[0])
    if support.Volume<0:support.reverse()
    assert support.isValid()
    for i in (-32,32):
        for j in (-32,32):
            support=support.cut(Part.makeCylinder(3.3,20,Vector(i,j,-10)))
            support=support.cut(Part.makeCylinder(5.5,8,Vector(i,j,1)))
    assert support.isValid() and len(support.Solids)==1
    support.Solids[0].exportStep(str(OUT/'nest.step'))
    shape=Part.read(str(OUT/'nest.step'))
    assert shape.isClosed() and shape.isValid() and len(shape.Solids)==1
    s=next(f.Surface for f in shape.Faces if isinstance(f.Surface,Part.BSplineSurface))
    ku=np.repeat(s.getUKnots(),s.getUMultiplicities())
    kv=np.repeat(s.getVKnots(),s.getVMultiplicities())
    pts=np.array([[list(q) for q in r] for r in s.getPoles()])
    surf=NdBSpline((ku,kv),pts,(3,3))
    # Sample the read-back STEPs against the raw upper and lower surfaces of
    # the stock file exported at the end of cutting. Outer deck has no features
    # in the part footprint. The nearest counterbore is beyond the part.
    xy,hi,lo=columns(CACHE/'cut.stl',.125)
    inside=np.max(abs(xy),axis=1)<=26
    xyz=surf((xy[inside]+26)/52)
    assert abs(xyz[:,:2]-xy[inside]).max()<1e-7
    elev=np.full(len(xy),8.)
    elev[inside]=xyz[:,2]
    clearance=lo-elev
    pad=np.linalg.norm(xy,axis=1)<4.25
    print('min',clearance.min(),xy[clearance.argmin()],'pad',np.abs(clearance[pad]).max(),flush=True)
    assert clearance.min()>-1e-5 and abs(clearance[pad]).max()<1e-5
    fillet=(np.linalg.norm(xy,axis=1)>=6.8)&(elev<7.4)
    report=dict(solids=len(shape.Solids),closed=True,nest_sha256=sha(OUT/'nest.step'),
      stock_sha256=sha(CACHE/'cut.stl'),checked=len(lo),min_gap_mm=clearance.min(),
      gap_min_shoulder_mm=clearance[fillet].min(),gap_max_shoulder_mm=clearance[fillet].max(),
      pad_contact_mm2=float((np.abs(clearance)<1e-5).sum())*.125**2,
      deck_z_mm=8.,used_in_axis=False)
    print(report,flush=True)
    save(REPORT/'nest-check.json',report)
    shape.tessellate(.02)
    import MeshPart
    mesh=MeshPart.meshFromShape(Shape=shape,LinearDeflection=.025,AngularDeflection=.12,Relative=False)
    mesh.write(str(CACHE/'nest.stl'))
if __name__=='__main__':build()
