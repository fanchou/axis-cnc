"""Plan conical hub cleanup through neighbouring blades. Work datum at top centre."""
import numpy as np
from math import ceil
def meridian(r,pitch,limit):
    section=np.array([[12.5,0.],[14.,-6.],[17.,-26.],[25.,-32.]])
    for p,q in zip(section,section[1:]):
        dr,dz=q-p
        length=np.hypot(dr,dz)
        normal=np.array([-dz,dr])/length
        for rz in np.linspace(p,q,ceil(length/pitch)+1):
            rho,z=rz+normal*(r+.014)
            if z<=limit and z>=-32.+r+.012:yield rho,z

def plan_hub(a,r,step=.30,limit=-16,mode='hub'):
    # Keep the approach axis fixed in part space throughout each arc.
    # Select only new spans and stop at the first hidden station.
    rows=np.array(list(meridian(r,step,limit)))
    angles=np.radians(np.linspace(-4,36,56))
    grid=np.array([np.c_[rho*np.cos(angles),rho*np.sin(angles),np.full(len(angles),z)] for rho,z in rows])
    taken=np.zeros(grid.shape[:2],bool)
    opts=[(9,-65),(9,95),(6,12),(16,-65),(18,100),(10,55),(11,-33),(6,130),(18,45),(25,90),(25,-65)]
    if mode=='hub':opts.insert(0,(0,90))
    if mode=='hub_guard':opts.insert(0,(0,90))
    for tilt,bearing in opts:
        t,b=np.radians([tilt,bearing])
        axis=np.array([np.sin(t)*np.cos(b),np.sin(t)*np.sin(b),np.cos(t)])
        xyz=grid.reshape(-1,3)
        rays=np.c_[xyz,np.tile(axis,(len(xyz),1))]
        hits=np.array(a(op='ball_contacts',radius=r+.009,rays=rays.tolist()),dtype=float).reshape(taken.shape)
        clear=np.isfinite(hits)&(hits<.042)
        if mode=='hub_guard':
            clear&=(np.degrees(angles)[None,:]<4.)|(np.degrees(angles)[None,:]>22.)|(rows[:,0,None]>21.)
        mask=clear&~taken
        if not mask.any():continue
        tips=grid+axis*(np.nan_to_num(hits).clip(0,None)-r)[:,:,None]
        for j,usable in enumerate(clear):
            for l,h in np.flatnonzero(np.diff(np.r_[False,usable,False])).reshape(-1,2):
                keep=np.flatnonzero(mask[j,l:h])+l
                if len(keep)<3:continue
                x=max(l,keep[0]-1)
                y=min(h,keep[-1]+2)
                taken[j,x:y]=True
                path=tips[j,x:y]
                def retract(p):return p+axis*(6.-p[2])/axis[2]
                route=np.vstack((retract(path[0]),path,retract(path[-1])))
                yield np.c_[route,np.tile([float(tilt),90.-bearing],(len(route),1))]
    print('hub stations',int(taken.sum()),'of',taken.size,flush=True)
