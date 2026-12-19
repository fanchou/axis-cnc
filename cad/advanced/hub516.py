"""Reachable hub / blade-root finishing paths. Offline AXIS simulation."""
import FreeCAD
from math import pi,cos,sin,ceil
from pathlib import Path
import numpy as np
from finish516 import WORK,ROOT,ENGINE,project,key_slot,prepend,start,finish
from check_finish516 import Replay,attempt
from blade_cam import emit
from rest_cam import Operations


def starting(keyway=True):
    j=project('impeller')
    for stage in ('extra','second'):
        src=WORK/('impeller-'+stage+'.nc')
        assert src.read_text().endswith('M30\n')
        prepend(j,src.read_text().rstrip()[:-3])
    if keyway:key_slot(j,'impeller')
    return j


def hub(t,pitch,low):
    """Use the meridian defined by the STEP hub with a normal ball offset."""
    theta=np.linspace(-4,36,51)*pi/180
    unit=np.c_[np.cos(theta),np.sin(theta)]
    profile=np.array([[14.,-6.],[17.,-26.],[25.,-32.]])
    for p,q in zip(profile,profile[1:]):
        delta=q-p
        length=np.linalg.norm(delta)
        normal=np.array([-delta[1],delta[0]])/length
        for rz in np.linspace(p,q,ceil(length/pitch)+1):
            r,z=rz+normal*t
            if z>-13. or z<low:continue
            yield np.c_[r*unit,theta*0+z],unit


def launch(a,rows,opts,radius,keep=3):
    """Cast each pose to the original, closed STL from the spindle side.
    Select whole neighbouring strokes that cover unvisited parts of the row.
    Never jump to another pose through an obstruction.
    """
    centers=np.array([c for c,u in rows])
    unit=np.array([u for c,u in rows])
    taken=np.zeros(centers.shape[:2],dtype=bool)
    for tilt,lead in opts:
        phi=lead*pi/180
        t=tilt*pi/180
        xy=unit@np.array([[cos(phi),sin(phi)],[-sin(phi),cos(phi)]])
        axis=np.concatenate([sin(t)*xy,np.full((*xy.shape[:2],1),cos(t))],axis=-1)
        rays=np.concatenate((centers,axis),axis=-1).reshape(-1,6)
        dist=a(op='ball_contacts',radius=radius+.011,rays=rays.round(8).tolist())
        shift=np.array(dist,dtype=float).reshape(taken.shape)
        valid=np.isfinite(shift)&(shift<.095)&(shift>-.5)
        origins=centers+axis*(np.nan_to_num(shift).clip(0,None)-radius)[:,:,None]
        for j,usable in enumerate(valid):
            az=np.degrees(np.unwrap(np.arctan2(axis[j,:,0],axis[j,:,1])))
            row=np.c_[origins[j],np.full(len(az),tilt),az]
            def above(i):
                return np.r_[origins[j,i]+(6-origins[j,i,2])/cos(t)*axis[j,i],tilt,az[i]]
            for l,h in np.flatnonzero(np.diff(np.r_[False,usable,False])).reshape(-1,2):
                active=np.flatnonzero(~taken[j,l:h])+l
                if len(active)<keep:continue
                x=max(l,active[0]-1)
                y=min(h,active[-1]+2)
                taken[j,x:y]=True
                yield np.vstack((above(x),row[x:y],above(y-1)))


def impeller_hub(j,diameter=2.7,step=.38,engine=ENGINE):
    r=diameter/2
    tool=4
    if diameter!=2.7:
        tools=j['setup']['tools']
        assert len(tools)==7
        tool=8
        tools.append(dict(tools[3],id=8,diameter=diameter))
    a=Replay(engine)
    try:
        a(op='reference',path=str(ROOT/'cad/advanced/models/impeller/impeller.stl'),
          setup=j['setup'],code='G0 Z5\nM30')
        rows=list(hub(r+.015,step,-32+r+.014))
        paths=list(launch(a,rows,[(8,-66),(10,69),(3,0),(16,-79),(19,73)],r))
        print('hub',len(paths),'rows per sector',sum(len(p) for p in paths),flush=True)
    finally:
        a.close()
    ops=Operations(j)
    ops.lines=start('STEP HUB CONTINUOUS CONTACT FINISH',tool,9200)
    emit(ops,paths,True)
    finish(ops.lines)
    return prepend(j,'\n'.join(ops.lines))


if __name__=='__main__':
    j=impeller_hub(starting())
    attempt('impeller',j,'hub')
