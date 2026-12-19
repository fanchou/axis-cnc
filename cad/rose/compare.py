"""Compare exported stock columns directly with the native B-spline STEP.
No STL target or analytical height field is used for nominal surface lookup.
"""
import FreeCAD
import Part
from design import *
from scipy.interpolate import NdBSpline
from scipy.spatial import cKDTree

def columns(mesh,pitch):
    data=np.memmap(mesh,mode='r',offset=84,dtype=[
        ('n','<f4',(3,)),('v','<f4',(3,3)),('attr','<u2')])
    def sheet(sign):
        q=data['v'][data['n'][:,2]==sign][::2].astype(float)
        lo=q.min(axis=1)
        hi=q.max(axis=1)
        assert abs(hi-lo-[pitch,pitch,0]).max()<1e-5
        mid=(lo+hi)*.5
        return mid[np.lexsort((mid[:,0],mid[:,1]))]
    upper,lower=sheet(1),sheet(-1)
    assert np.array_equal(upper[:,:2],lower[:,:2])
    return upper[:,:2],upper[:,2]+H,lower[:,2]+H

def compare():
    result=json.loads((REPORT/'verification.json').read_bytes())
    assert result['step_sha256']==sha(OUT/'rose.step') and result['stock_sha256']==sha(CACHE/'cut.stl')
    pitch=result['setup']['pitch']
    xy,hi,lo=columns(CACHE/'cut.stl',pitch)
    assert abs((hi-lo).sum()*pitch**2-result['regular']['solid']['stock_mm3'])<.001
    part=Part.read(str(OUT/'rose.step'))
    assert part.isValid() and part.isClosed() and len(part.Solids)==1
    n=round(result['setup']['width']/pitch)
    idx=np.rint(xy/pitch+(n-1)*.5).astype(int)
    live=idx[:,1]*n+idx[:,0]
    axis=(np.arange(n)-(n-1)*.5)*pitch
    xy=np.stack(np.meshgrid(axis,axis),axis=-1).reshape(-1,2)
    nominal=np.full((2,len(xy)),np.nan)
    maxerr=0
    for face in part.Faces:
        s=face.Surface
        if not isinstance(s,Part.BSplineSurface) or min(s.UDegree,s.VDegree)!=3:continue
        assert not s.isURational() and not s.isVRational()
        ku=np.repeat(s.getUKnots(),s.getUMultiplicities())
        kv=np.repeat(s.getVKnots(),s.getVMultiplicities())
        pts=np.array([[list(q) for q in r] for r in s.getPoles()])
        surf=NdBSpline((ku,kv),pts,(3,3))
        out=nominal[int(pts[:,:,2].mean()<15.5)]
        mask=np.isnan(out)
        for j in range(2):
            mask&=(xy[:,j]>=pts[:,:,j].min()-1e-7)&(xy[:,j]<=pts[:,:,j].max()+1e-7)
        idx=np.flatnonzero(mask)
        start=np.array([ku[0],kv[0]])
        end=np.array([ku[-1],kv[-1]])
        nodes=np.stack(np.meshgrid(*np.linspace(start,end,15).T),axis=2).reshape(-1,2)
        ref=cKDTree(surf(nodes)[:,:2])
        d,i=ref.query(xy[idx])
        uv=nodes[i]
        for _ in range(5):
            err=surf(uv)[:,:2]-xy[idx]
            a,c=surf(uv,nu=(1,0))[:,:2].T
            b,d=surf(uv,nu=(0,1))[:,:2].T
            det=a*d-b*c
            u,v=err.T
            step=np.c_[d*u-b*v,a*v-c*u]/det[:,None]
            uv=np.clip(uv-step,start,end)
        xyz=surf(uv)
        err=np.linalg.norm(xyz[:,:2]-xy[idx],axis=1)
        good=err<1e-7
        out[idx[good]]=xyz[good,2]
        if good.any():maxerr=max(maxerr,err[good].max())
    covered=np.isfinite(nominal).all(axis=0)
    absent=covered.copy()
    absent[live]=False
    print('cleared cells inside STEP',absent.sum(),xy[absent][:8],flush=True)
    nominal=nominal[:,live]
    xy=xy[live]
    valid=covered[live]
    print('covered',valid.sum(),'of',len(xy),'unmatched',xy[~valid][:8],flush=True)
    dz=np.stack([hi-nominal[0],nominal[1]-lo])
    left=np.maximum(dz,0).sum(axis=0)
    over=np.maximum(-dz,0).sum(axis=0)
    report=dict(step_sha256=result['step_sha256'],stock_sha256=result['stock_sha256'],
        step_mm=pitch,total_columns=n*n,stock_columns=len(xy),matched=int(valid.sum()),unmatched=int((~valid).sum()),
        removed_inside_step=int(absent.sum()),
        max_xy_inversion_error_mm=float(maxerr),residual_volume_mm3=float(np.nansum(left)*pitch**2),
        missing_volume_mm3=float(np.nansum(over)*pitch**2),min_cut_vertical_web_mm=float((hi-lo).min()))
    for name,e,tol in [('over',over,.02),('left',left,.05)]:
        w=np.nanargmax(e)
        report[name]=dict(max_mm=float(e[w]),xy=xy[w].tolist(),above_limit=int((e>tol).sum()),limit_mm=tol)
    print(report,flush=True)
    save(REPORT/'step-check.json',report)
    assert valid.all() and not absent.any()
    assert report['over']['above_limit']==0 and report['left']['above_limit']==0
if __name__=='__main__':compare()
