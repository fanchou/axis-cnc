"""Watertight solid sampling and export. Bottom and top are distinct surfaces."""
from design import *

def stl_write(file,points,tris):
    p=points.astype('f4')[tris]
    normals=np.cross(p[:,1]-p[:,0],p[:,2]-p[:,0])
    lengths=np.linalg.norm(normals,axis=1)
    assert lengths.min()>1e-10
    normals/=lengths[:,None]
    a=np.zeros(len(tris),dtype=[('n','<f4',(3,)),('v','<f4',(3,3)),('t','<u2')])
    a['n']=normals
    a['v']=p
    file.write_bytes(b'ROSE / brass / mm / foot Z0'.ljust(80)+len(tris).to_bytes(4,'little')+a.tobytes())
    return (np.cross(p[:,0].astype(float),p[:,1].astype(float))*p[:,2]).sum()/6
import shapely
from scipy.spatial import Delaunay

def triangulate(loop,func,h,extra,limit,tolerance):
    poly=shapely.Polygon(loop)
    inside=poly.buffer(-.055)
    shapely.prepare(poly)
    shapely.prepare(inside)
    x,y=np.meshgrid(np.arange(-32,32,h),np.arange(-30,30,h*.866))
    x[::2]+=h*.5
    ok=shapely.contains_xy(inside,x,y)&(np.hypot(x-extra[0],y-extra[1])>.09)
    pts=np.vstack((loop,extra,np.c_[x[ok],y[ok]]))
    for i in range(8):
        tri=Delaunay(pts).simplices
        cent=pts[tri].mean(axis=1)
        tri=tri[shapely.contains_xy(poly,*cent.T)]
        assert len(tri)==len(pts)*2-2-len(loop),(len(tri),len(pts)*2-2-len(loop))
        z=func(*pts.T)
        edges=np.vstack((tri[:,:2],tri[:,1:],tri[:,::2][:,::-1]))
        edges=edges[edges[:,0]<edges[:,1]]
        mid=pts[edges].mean(axis=1)
        err=abs(func(*mid.T)-z[edges].mean(axis=1))
        cent=pts[tri].mean(axis=1)
        ec=abs(func(*cent.T)-z[tri].mean(axis=1))
        print('mesh',i,len(pts),'error',np.percentile(err,[99,100]),ec.max(),flush=True)
        if len(pts)>=limit or i==7:break
        inds=np.where((err>tolerance)&shapely.contains_xy(inside,*mid.T))[0]
        if not len(inds):break
        inds=inds[np.argsort(-err[inds])[:limit-len(pts)]]
        pts=np.vstack((pts,mid[inds]))
    return np.c_[pts,z],tri,dict(faces=len(tri),edge_midpoint_p99=float(np.percentile(err,99)),
        max_midpoint=float(err.max()),max_centroid=float(ec.max()))

def build():
    f=Field()
    loop=boundary()
    p,t,front=triangulate(loop,f.top,.32,f.peak,139000,.009)
    q,u,back=triangulate(loop,bottom,.49,[0.,0.],35000,.005)
    a=np.arange(len(loop));b=np.roll(a,-1)
    d=len(p)
    tri=np.vstack((t,u[:,::-1]+d,np.c_[a,a+d,b],np.c_[b,a+d,b+d]))
    xyz=np.vstack((p,q))
    edges=np.vstack((tri[:,:2],tri[:,1:],tri[:,::2][:,::-1])).astype('int64')
    key=edges[:,0]*len(xyz)+edges[:,1]
    assert len(np.unique(key))==len(key)
    assert np.array_equal(np.sort(key),np.sort(edges[:,1]*len(xyz)+edges[:,0]))
    thickness=p[:,2]-bottom(*p[:,:2].T)
    assert thickness.min()>1
    vol=stl_write(OUT/'rose.stl',xyz,tri)
    print('extent',np.ptp(xyz,axis=0),'triangles',len(tri),'thickness',thickness.min(),'volume',vol,flush=True)
    save(OUT/'check.json',dict(front=front,back=back,
        step_hash=sha(OUT/'rose.step'),stl_hash=sha(OUT/'rose.stl'),design=sha(HERE/'design.py'),
        volume_mm3=vol,size_mm=np.ptp(xyz,axis=0).tolist(),faces=len(tri),min_sampled_vertical_web_mm=thickness.min()))

if __name__=='__main__':build()
