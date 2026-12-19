"""Re-read the exported STEP and measure its surface fit to the design field."""
import FreeCAD
import Part
from design import *
def check():
    part=Part.read(str(OUT/'rose.step'))
    assert part.isValid() and part.isClosed() and len(part.Solids)==1
    field=Field()
    errors={'front':[],'rear':[],'wall':[]}
    for f in part.Faces:
        s=f.Surface
        if not isinstance(s,Part.BSplineSurface) or min(s.UDegree,s.VDegree)!=3:
            a,b,c,d=f.ParameterRange
            q=np.array([list(f.valueAt(u,v)) for u in np.linspace(a,b,151) for v in np.linspace(c,d,3)])
            errors['wall'].append(abs(rim_distance(*q[:,:2].T)[0]))
            continue
        assert not s.isURational() and not s.isVRational()
        def basis(knots,mults):
            k=np.repeat(knots,mults)
            return BSpline.design_matrix(np.linspace(k[0],k[-1],81),k,3).toarray()
        u=basis(s.getUKnots(),s.getUMultiplicities())
        v=basis(s.getVKnots(),s.getVMultiplicities())
        p=np.array([[list(q) for q in r] for r in s.getPoles()])
        x,y,z=[(u@p[:,:,i]@v.T).ravel() for i in range(3)]
        if z.min()>15.5:
            errors['front'].append(abs(z-field.top(x,y)))
        else:
            assert z.max()<15.5,z.max()
            errors['rear'].append(abs(z-bottom(x,y)))
    res={}
    for k,qs in errors.items():
        e=np.concatenate(qs)
        res[k]=dict(patches=len(qs),samples=len(e),p99_mm=np.percentile(e,99),max_mm=e.max())
        print(k,res[k])
    save(OUT/'step-fit.json',res)
if __name__=='__main__':check()
