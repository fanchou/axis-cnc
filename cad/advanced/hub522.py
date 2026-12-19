"""Compute reachable tool-tip trajectories from the impeller meridian.
All contact casts use the loaded mesh. Accepted cuts are tested on both
stock resolutions in Rust before any program patch is written.
"""
import FreeCAD
import numpy as np
import math, sys
from verify_axis521 import ROOT, Replay, read, json_save, project, DLL, OUT as PREV
from hub521 import meridian

D=ROOT/'build/axis522'

def stretches(mask):
    return np.flatnonzero(np.diff(np.r_[False,mask,False])).reshape(-1,2)

def passes(a,r,step=.30,mode='hub',depth=-14):
    rows=np.array(list(meridian(r,step,depth)))
    angle=np.linspace(-5,35,51)
    theta=np.radians(angle)
    # Along the steep hub wall the acceptable radial error is tiny.
    # Retain a small measurable mesh allowance even on the outer taper.
    for row in rows:
        n=np.array([1.,.15]) if row[1]>-26. else np.array([.75,1.])
        row-=n/np.linalg.norm(n)*.007
    grid=np.array([np.c_[rho*np.cos(theta),rho*np.sin(theta),np.full(len(theta),z)] for rho,z in rows])
    opts=[(0,0,False),(7,-72,True),(8,84,True),(6,12,False),(14,-68,True),(14,92,True),
          (11,-33,False),(18,52,True),(18,-65,False),(21,95,False)]
    if mode=='linked':opts=opts[1:]+opts[:1]
    if mode=='vertical':opts=opts[:1]
    taken=np.zeros(grid.shape[:2],bool)
    for tilt,lead,follow in opts:
        az=lead+angle if follow else np.full(len(angle),lead)
        if tilt==0: az[:]=90.
        t,b=np.radians(tilt),np.radians(az)
        axis=np.c_[np.sin(t)*np.cos(b),np.sin(t)*np.sin(b),np.full(len(b),np.cos(t))]
        rays=np.concatenate((grid,np.broadcast_to(axis,grid.shape)),axis=-1)
        hit=np.array(a(op='ball_contacts',radius=r+.006,rays=rays.reshape(-1,6).tolist()),float).reshape(taken.shape)
        clear=np.isfinite(hit)&(hit<.055)
        mask=clear&~taken
        tips=grid+axis*(np.nan_to_num(hit).clip(0,None)-r)[:,:,None]
        for j,usable in enumerate(clear):
            for l,h in stretches(usable):
                keep=np.flatnonzero(mask[j,l:h])+l
                if len(keep)==0:continue
                x=max(l,keep[0]-1)
                y=min(h,keep[-1]+2)
                taken[j,x:y]=True
                yield np.c_[tips[j,x:y],np.full(y-x,tilt),90.-az[x:y]]

def rotate(paths,count):
    for i in range(count):
        deg=40*i
        u,v=np.cos(np.radians(deg)),np.sin(np.radians(deg))
        for p in paths:
            q=p.copy()
            q[:,:2]=p[:,:2]@np.array([[u,v],[-v,u]])
            if np.any(p[:,3]):q[:,4]-=deg
            yield q.round(5).tolist()

def deck(t,mode):
    import Part
    from blade_cam import blade_faces, MODELS
    r=t['diameter']/2
    for pair,npt in zip(blade_faces(Part.read(str(MODELS/'impeller/impeller.step'))),[216,154]):
        face=pair[1]
        v=np.linspace(0,1,npt)
        def sample(u):
            return np.array([list(face.valueAt(i,j)) for i,j in zip(u,v)])-[0.,0.,39.]
        u=np.full(npt,4.)
        height=sample(u-1.)[:,2]-sample(u)[:,2]
        z=-31.993
        for _ in range(6):
            xyz=sample(u)
            u-=(z-xyz[:,2])/height
        xyz=sample(u)
        normal=np.array([list(face.normalAt(i,j))[:2] for i,j in zip(u,v)])
        side=normal/np.linalg.norm(normal,axis=1,keepdims=True)
        mask=np.linalg.norm(xyz[:,:2],axis=1)>25.3
        for allowance in [.025,.075,.18,.45]:
            points=xyz.copy()
            points[:,:2]+=side*(r+allowance)
            points[:,2]=z
            for i,j in stretches(mask):
                for segment in np.array_split(points[i:j],math.ceil((j-i)/41)):
                    yield np.c_[segment,np.zeros((len(segment),2))]

def flank(a,t,mode):
    import Part
    from blade_cam import blade_faces, MODELS
    r=t['diameter']/2
    for pair,npt in zip(blade_faces(Part.read(str(MODELS/'impeller/impeller.step'))),[170,132]):
        face=pair[0]
        v=np.linspace(0,1,npt)
        def sample(u):
            pts=np.array([list(face.valueAt(i,j)) for i,j in zip(u,v)])-[0.,0.,39.]
            norms=np.array([list(face.normalAt(i,j)) for i,j in zip(u,v)])
            return pts+norms*(r+.014),norms
        u=np.ones(npt)
        height=sample(u+1.)[0][:,2]-sample(u)[0][:,2]
        for level in [0,.36,.77,1.18,1.62,2.1,2.7,3.45,4.3]:
            z=-32.+r+.009+level
            for _ in range(6):
                xyz,n=sample(u)
                u+=(z-xyz[:,2])/height
            xyz,n=sample(u)
            side=n[:,:2]/np.linalg.norm(n[:,:2],axis=1,keepdims=True)
            tangent=np.c_[-side[:,1],side[:,0]]
            slope=-n[:,2:]/np.linalg.norm(n[:,:2],axis=1,keepdims=True)
            done=np.zeros(npt,bool)
            for lead,lean in [(0.,.05),(-.25,.025),(.24,.025),(-.43,.02),(.43,.025),(-.60,.02)]:
                axis=np.c_[(slope+lean)*side+lead*tangent,np.ones(npt)]
                axis/=np.linalg.norm(axis,axis=1,keepdims=True)
                hit=np.array(a(op='ball_contacts',radius=r+.006,rays=np.c_[xyz,axis].tolist()),float)
                ok=np.isfinite(hit)&(hit<.04)
                if not (ok&~done).any():continue
                tips=xyz+axis*(np.nan_to_num(hit).clip(0,None)-r)[:,None]
                c=np.degrees(np.unwrap(np.arctan2(axis[:,0],axis[:,1])))
                poses=np.c_[tips,np.degrees(np.arccos(axis[:,2])),c]
                for l,h in stretches(ok):
                    keep=np.flatnonzero(~done[l:h])+l
                    if len(keep)<3:continue
                    i=max(l,keep[0]-1)
                    j=min(h,keep[-1]+2)
                    yield poses[i:j]
                    done[i:j]=True

def pivot(a,r,step):
    # Aim the shank through a fixed opening above the cutting plane. Both
    # angles evolve along the contact curve, not just on the retract.
    rows=np.array(list(meridian(r,step,-19)))
    theta=np.radians(np.linspace(-5,35,62))
    grid=np.array([np.c_[rho*np.cos(theta),rho*np.sin(theta),np.full(len(theta),z)] for rho,z in rows])
    taken=np.zeros(grid.shape[:2],bool)
    for radius,bearing in [(16.7,8),(16.,25),(18.1,-13),(22.,44),(18.,59),(23.,-30)]:
        b=np.radians(bearing)
        opening=np.array([radius*np.cos(b),radius*np.sin(b),6.])
        axis=opening-grid
        axis/=np.linalg.norm(axis,axis=-1,keepdims=True)
        rays=np.concatenate((grid,axis),axis=-1)
        hit=np.array(a(op='ball_contacts',radius=r+.005,rays=rays.reshape(-1,6).tolist()),float).reshape(taken.shape)
        ok=np.isfinite(hit)&(hit<.042)&(hit>-.12)
        tip=grid+axis*(np.nan_to_num(hit).clip(-.006,None)-r)[:,:,None]
        c=np.degrees(np.unwrap(np.arctan2(axis[:,:,0],axis[:,:,1]),axis=1))
        tilt=np.degrees(np.arccos(axis[:,:,2]))
        for j,usable in enumerate(ok):
            for l,h in stretches(usable):
                need=np.flatnonzero(~taken[j,l:h])+l
                if len(need)<3:continue
                i=max(l,need[0]-1)
                k=min(h,need[-1]+2)
                if np.max(abs(np.diff(c[j,i:k])))>6:continue
                taken[j,i:k]=True
                path=np.c_[tip[j,i:k],tilt[j,i:k],c[j,i:k]]
                yield path[::-1] if j%2 else path

def root_seam(a,t):
    # Intersect the two offset surfaces (deck / undercut flank), maintaining
    # the same finish allowance across the full STEP seam on both blade types.
    import Part
    from blade_cam import blade_faces, MODELS
    r=t['diameter']/2
    for pair,npt in zip(blade_faces(Part.read(str(MODELS/'impeller/impeller.step'))),[370,276]):
        face=pair[0]
        v=np.linspace(0,1,npt)
        def sample(u):
            pts=np.array([list(face.valueAt(i,j)) for i,j in zip(u,v)])-[0.,0.,39.]
            normals=np.array([list(face.normalAt(i,j)) for i,j in zip(u,v)])
            return pts+normals*(r+.005),normals
        u=np.ones(npt)
        height=sample(u+1.)[0][:,2]-sample(u)[0][:,2]
        for _ in range(7):
            xyz,n=sample(u)
            u+=(-32.+r+.0035-xyz[:,2])/height
        xyz,n=sample(u)
        norm=np.linalg.norm(n[:,:2],axis=1,keepdims=True)
        axis=np.c_[n[:,:2]/norm*(-n[:,2:]/norm+.037),np.ones(npt)]
        axis/=np.linalg.norm(axis,axis=1,keepdims=True)
        hit=np.array(a(op='ball_contacts',radius=r+.0032,rays=np.c_[xyz,axis].tolist()),float)
        clear=np.isfinite(hit)&(hit<.006)
        tips=xyz+axis*(np.nan_to_num(hit).clip(0,None)-r)[:,None]
        c=np.degrees(np.unwrap(np.arctan2(axis[:,0],axis[:,1])))
        poses=np.c_[tips,np.degrees(np.arccos(axis[:,2])),c]
        for i,j in stretches(clear):
            if j-i<3:continue
            yield poses[i:j]

def candidates(a,setup,count,step,mode):
    for t in setup['tools']:
        if mode=='deck':
            if t['profile']!='standard' or t['ball'] or t['flute']<32.:continue
            paths=list(deck(t,mode))
        elif mode=='pivot':
            if not t['ball']:continue
            paths=list(pivot(a,t['diameter']/2.,step))
        elif mode=='seam':
            if not t['ball']:continue
            paths=list(root_seam(a,t))
        elif mode=='flank':
            if not t['ball']:continue
            paths=list(flank(a,t,mode))
        else:
            if not t['ball']:continue
            paths=list(passes(a,t['diameter']/2.,step,mode))
        # Keep like tilts together, minimizing long rewinds at every lift.
        cuts=list(rotate(paths,count))
        print(t['id'],len(cuts),sum(map(len,cuts)),flush=True)
        yield dict(tool=t['id'],paths=cuts)

def plan(dll,name='pilot',count=1,step=.3,mode='hub',minimum=.002,feed=140,blank=''):
    a=Replay(dll)
    try:
        j=read(D/(blank+'base.axis'))
        f=read(D/(blank+'fine.axis'))
        a(op='load',**j)
        opts=list(candidates(a,j['setup'],count,step,mode))
        result=a(op='route_plan',fine_blank=f['geometry']['blank'],options=opts,feed=feed,min_mm3=minimum)
        code=result.pop('code')
        print(result,flush=True)
        json_save(D/(name+'.json'),result)
        if code:
            (D/(name+'.nc')).write_text(code,encoding='ascii',newline='\n')
            for item,label in [(j,'base'),(f,'fine')]:
                item['code']=code
                if label=='fine':
                    item['geometry']={'blank':item['geometry']['blank']}
                v=a(op='load',**item)
                if label=='base':
                    z=a(op='verify')
                    print(label,v['segments'],z['alarm'],{k:z['solid'][k] for k in ('residual_mm3','missing_mm3','high')},flush=True)
                item['geometry']['blank']=a(op='rest_blank')['blank']
                item['code']='G0 Z26\nG0 Z25\nM30\n'
                json_save(D/(name+label+'.axis'),item)
    finally:a.close()
if __name__=='__main__':
    _,lib,name,num,step,mode,minimum,feed,*other=sys.argv
    plan((ROOT/'build/AXIS-CNC-v5.22.0/cnc_engine.dll') if lib=='release' else D/(lib+'.dll'),name,int(num),float(step),mode,float(minimum),int(feed),*other)
