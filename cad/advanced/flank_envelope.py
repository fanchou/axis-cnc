"""Tool centre height on a radial cut through a ruled cam groove.
Work in axial, tangential and vertical coordinates. Trim each triangle by the
tool end plane and maximize its height plus the cutter disk over every edge.
"""
import numpy as np


def edge_height(p,q,r):
    """Maximize z + sqrt(r²-u²) for an affine edge restricted to the disk."""
    u,z=p.T
    v,h=q.T
    du=v-u
    dz=h-z
    l=np.hypot(du,dz)
    stationary=np.divide(dz*r*np.sign(du),l,out=np.zeros_like(u),where=l>1e-14)
    reach=np.minimum(np.maximum(stationary,np.minimum(u,v)),np.maximum(u,v))
    valid=np.abs(reach)<=r
    part=np.divide(reach-u,du,out=(h>z).astype(float),where=np.abs(du)>1e-14)
    return np.where(valid,z+part*dz+np.sqrt(np.maximum(0,r*r-reach*reach)),-np.inf)


def radial_limit(triangles,angles,rhos,r):
    out=np.full((len(rhos),len(angles)),-np.inf)
    x,y,z=triangles.transpose(2,0,1)
    for start in range(0,len(angles),32):
        t=angles[start:start+32,None,None]
        ca,sa=np.cos(t),np.sin(t)
        u=y*ca-x*sa
        w=x*ca+y*sa
        i,j=np.nonzero((u.min(2)<=r)&(u.max(2)>=-r)&(w.max(2)>=min(rhos)))
        edges=np.stack([u[i,j],z[j]],axis=-1)
        depth=w[i,j]
        for level,rho in enumerate(rhos):
            keep=depth.max(1)>=rho
            v=edges[keep]
            d=depth[keep]-rho
            result=np.full(len(v),-np.inf)
            first=np.zeros((len(v),2))
            crossed=np.zeros(len(v),bool)
            for l in range(3):
                a,b=v[:,l-1],v[:,l]
                left,right=d[:,l-1],d[:,l]
                valid=(left>=0)&(right>=0)
                result[valid]=np.maximum(result[valid],edge_height(a[valid],b[valid],r))
                hit=(left>=0)^(right>=0)
                if not hit.any():continue
                # Cyclic order supplies precisely two intersections.
                h=np.flatnonzero(hit)
                f=left[h]/(left[h]-right[h])
                cut=a[h]+f[:,None]*(b[h]-a[h])
                end=np.where((left[h]>=0)[:,None],a[h],b[h])
                result[h]=np.maximum(result[h],edge_height(end,cut,r))
                mask=crossed[h]
                idx=h[mask]
                result[idx]=np.maximum(result[idx],edge_height(first[idx],cut[mask],r))
                first[h]=cut
                crossed[h]=~mask
            assert not crossed.any()
            np.maximum.at(out[level],i[keep]+start,result)
    assert np.isfinite(out).all()
    return out


def constraints(faces,theta,rhos,r):
    x,y,z=faces.transpose(2,0,1)
    radius=np.hypot(x,y)
    near=(radius.min(1)>40.9)&(radius.max(1)<48.1)
    dz=z-(-34.5+12*np.sin(3*np.arctan2(y,x)+.25))
    walls=[]
    for side in (-1,1):
        mask=near&(np.abs(dz-side*5).max(1)<.025)
        part=faces[mask].copy()
        assert len(part)>2500
        part[:,:,2]*=-side
        walls.append(-side*radial_limit(part,theta,rhos,r))
    return walls
