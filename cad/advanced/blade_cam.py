"""STEP-guided continuous 5-axis finishing for the nine-pair AXIS impeller.
Run with the same FreeCAD Python as solid_cam.py. Only the reference and a
simulation program are written. Stock, support and acceptance remain in Rust.
"""
import FreeCAD
import Part
import math
import os
import numpy as np
from verify_workpieces import MODELS, ROOT, Replay, digest

R = 1.35
ALLOWANCE = .014
GAP = .010
PITCH = .6


def blade_faces(shape):
    # Pick both flanks and crest of each blade by matching shared edges.
    # Refuse a revised loft with different parameterization instead of relying
    # on incidental OCCT face indices.
    for x, y in [(18.113, 4.539), (36.020, 10.920)]:
        def matches(f):
            if not (f.Area > 500 and isinstance(f.Surface, Part.BSplineSurface)):
                return False
            p = f.valueAt(1., 0.)
            return (math.dist(list(p), (x,y,6.3)) < .002
                    and abs(f.ParameterRange[1]-2) < 1e-6 and f.normalAt(1.5,.5).z < 0)
        faces = [f for f in shape.Faces if matches(f)]
        if len(faces) != 1:
            raise ValueError('叶轮放样面或导向曲线已改变，须重选叶面')
        overhang = faces[0]
        def match(u, edge):
            found = [f for f in shape.Faces if isinstance(f.Surface, Part.BSplineSurface)
                     and abs(f.ParameterRange[0]-u) < 1.e-6
                     and (f.valueAt(u,0)-edge).Length < .002]
            if len(found) != 1:
                raise ValueError('无法唯一识别叶轮相邻曲面')
            return found[0]
        crest = match(2., overhang.valueAt(2,0))
        front = match(3., crest.valueAt(3,0))
        yield overhang,front,crest


def blade_rows(faces, samples):
    v = np.linspace(0.,1.,samples)
    def surface(face,u):
        xyz=np.array([list(face.valueAt(i,j)) for i,j in zip(u,v)])-[0,0,39]
        n=np.array([list(face.normalAt(i,j)) for i,j in zip(u,v)])
        return xyz+n*(R+ALLOWANCE),n
    for face,base,du in [(faces[1],3.,1.),(faces[0],2.,-1.)]:
        # Measure pitch on the offset surface. March from the crest down,
        # terminating each radial station individually at the backplate.
        top,_=surface(face,v*0+base)
        bottom,_=surface(face,v*0+base+du)
        length=np.linalg.norm(top-bottom,axis=1)
        floor=-32+R+ALLOWANCE
        for k in range(math.ceil(length.max()/PITCH)+1):
            u=base+du*np.minimum(1.,k*PITCH/length)
            center,n=surface(face,u)
            active=center[:,2]>floor-PITCH
            if not active.any():
                break
            if (center[:,2]<floor).any():
                u-=du*np.maximum(0.,floor-center[:,2])/(top[:,2]-bottom[:,2])
                center,n=surface(face,u)
                center[:,2]=np.maximum(center[:,2],floor)
            axis=np.zeros_like(n)
            axis[:,2]=1
            if du<0:
                # Follow the back tangent with clearance for the shank.
                side=n[:,:2]/np.linalg.norm(n[:,:2],axis=1,keepdims=True)
                axis[:,:2]=side*(.022-n[:,2:]/np.linalg.norm(n[:,:2],axis=1,keepdims=True))
                axis/=np.linalg.norm(axis,axis=1,keepdims=True)
                active &= np.linalg.norm(center[:,:2],axis=1)>25.5
            yield center,axis,active
        if du<0:
            u=1+(.7+R+.28)/(top[:,2]-bottom[:,2])
            for repeat in range(3):
                center,n=surface(face,u)
                u+=(floor-center[:,2])/(top[:,2]-bottom[:,2])
            side=n[:,:2]/np.linalg.norm(n[:,:2],axis=1,keepdims=True)
            axis=np.c_[side*(.022-n[:,2:]/np.linalg.norm(n[:,:2],axis=1,keepdims=True)),np.ones(len(v))]
            axis/=np.linalg.norm(axis,axis=1,keepdims=True)
            for d in (.6,1.2,2.2):
                c=center.copy()
                c[:,:2]+=side*d
                yield c,axis,np.linalg.norm(c[:,:2],axis=1)>25.5
    for u in np.linspace(2.,3.,7):
        center,_=surface(faces[2],v*0+u)
        yield center,np.tile([0.,0.,1.],(len(v),1)),np.ones(len(v),bool)


def hub_rows():
    # Revolved hub section from the design. The full mesh trims every
    # revolution at the actual blade, including the hidden leading edge.
    a=np.linspace(0.,math.radians(40),26)
    unit=np.c_[np.cos(a),np.sin(a)]
    profile=np.array([[12.5,0.],[14.,-6.],[17.,-26.],[25.,-32.]])
    for p,q in zip(profile,profile[1:]):
        dr,dz=q-p
        length=math.hypot(dr,dz)
        normal=np.array([-dz,dr])/length
        for rz in np.linspace(p,q,math.ceil(length/PITCH)+1):
            r,z=rz+normal*(R+ALLOWANCE)
            # Keep vertical passes out of the thin web beside each leading
            # edge. The indexed flat mill reaches this zone first.
            if z>=-32+R+GAP:
                yield np.c_[r*unit,a*0+z],np.tile([0.,0.,1.],(len(a),1)),(z>=-16.)|(a<.07)|(a>.56)


def rough_flank(face, fraction, radial_stock):
    # Solve for contact height, including the vertical projection of the ball
    # compensation. Four iterations converge on this loft. The lower three
    # strokes leave progressively less material on the overhanging flank.
    v = np.linspace(0, 1, math.ceil(1/.007)+1)
    def xyz(u):
        return np.array([list(face.valueAt(i,j)) for i,j in zip(u,v)])-[0,0,39]
    top, bottom = xyz(v*0+2.), xyz(v*0+1.)
    height = np.full_like(v,.25)
    for _ in range(4):
        u = 1.+height
        normal = np.array([list(face.normalAt(i,j)) for i,j in zip(u,v)])
        root = -32+R+.024-normal[:,2]*(R+.052)
        height = (root-bottom[:,2])/(top[:,2]-bottom[:,2])
        height += (1-height)*fraction
    center = xyz(u)+normal*(R+.052)
    size = np.linalg.norm(normal[:,:2],axis=1)
    side = normal[:,:2]/size[:,None]
    center[:,:2] += side*radial_stock
    # Tilt out toward the free side, slightly beyond the tangent. The center
    # of the ball, the programmed tip and the tool axis are distinct.
    slope = np.maximum(-normal[:,2]/size+.014,0)
    axis = np.c_[side*slope[:,None],np.ones(len(v))]
    axis /= np.linalg.norm(axis,axis=1,keepdims=True)
    keep = np.linalg.norm(center[:,:2],axis=1)>24. if fraction else np.ones(len(v),bool)
    return center,axis,keep


def clear_routes(engine, rows, gap=GAP, max_shift=.10):
    # Approach the entire CAD mesh from the spindle, including adjacent
    # blades. Split at obstructions rather than feeding across missing poses.
    rows=list(rows)
    center,axis,active=(np.concatenate(arrays) for arrays in zip(*rows))
    rays=np.c_[center,axis]
    hits=engine(op='ball_contacts',radius=R+gap,rays=np.round(rays,7).tolist())
    shift=np.asarray(hits,dtype=float)
    valid=active & ~(shift>max_shift)
    center=center+axis*np.nan_to_num(shift.clip(0,None))[:,None]
    tips = center-axis*R
    ac = np.c_[np.degrees(np.arccos(axis[:,2])),np.rad2deg(np.unwrap(np.arctan2(axis[:,0],axis[:,1])))]
    poses = np.c_[tips,ac]
    def above(k):
        return np.r_[tips[k]+(5-tips[k,2])/axis[k,2]*axis[k],ac[k]]
    start=0
    for row,_,_ in rows:
        keep=valid[start:start+len(row)]
        for i,j in np.flatnonzero(np.diff(np.r_[False,keep,False])).reshape(-1,2)+start:
            if j>i+1:
                yield np.vstack([above(i),poses[i:j],above(j-1)])
        start+=len(row)


def add_finish(ops):
    path=MODELS/'impeller'
    step=path/'impeller.step'
    shape=Part.read(str(step))
    if len(shape.Solids)!=1 or not shape.isValid():
        raise ValueError('需要有效单实体叶轮')
    faces=list(blade_faces(shape))
    engine=Replay(os.environ.get('AXIS_CAM_DLL',ROOT/'native/target/release/cnc_engine.dll'))
    paths=[]
    try:
        engine(op='reference',path=str(path/'impeller.stl'),code='G0 Z5\nM30',setup=ops.setup)
        rough=[rough_flank(pair[0],h,offset)
               for h,offset in ([(0.,v) for v in (3.,1.5,0.)]+[(v,0.) for v in (.13,.32,.55,.77,.95)])
               for pair in faces]
        rough_paths=list(clear_routes(engine,rough,.018,.16))
        paths.extend(clear_routes(engine,hub_rows()))
        for pair,samples in zip(faces,[121,86]):
            paths.extend(clear_routes(engine,blade_rows(pair,samples)))
    finally:
        engine.close()
    if len(rough_paths)!=16 or not paths:
        raise ValueError('未找到可达叶面')
    ops.start('CONTINUOUS BALL FLANK FINISH',2*R,35,44,True)
    ops.record[-1].update(step_hash=digest(step),pairs=9,rough_tracks=len(rough_paths)*9,tracks=len(paths)*9,pitch=PITCH)
    emit(ops,rough_paths,False)
    emit(ops,paths,True)
    ops.end()


def emit(ops,paths,alternate):
    def cmd(p):
        x,y,z,a,c=p
        return f'X{x:.4f} Y{y:.4f} Z{z:.4f}' + (f' A{a:.4f} C{c:.4f}' if a else '')
    last=0
    line=ops.lines.append
    for i in range(9):
        t=i*40*np.pi/180
        rot=np.array([[np.cos(t),np.sin(t)],[-np.sin(t),np.cos(t)]])
        for path in paths:
            m=path.copy()
            m[:,:2]=m[:,:2]@rot
            if m[0,3]:
                m[:,4]-=40*i
                # Alternate strokes when that shortens the rotary traverse.
                def travel(angle):
                    return abs(math.remainder(angle-last,360))
                if alternate and travel(m[-1,4])<travel(m[0,4]):
                    m=m[::-1]
                m[:,4]+=round((last-m[0,4])/360)*360
                last=m[-1,4]
            line('G0 '+cmd(m[0])+('' if m[0,3] else ' A0'))
            for k,pose in enumerate(m[1:]):
                line('G1 '+cmd(pose)+(' F110' if not k else ' F400' if k==1 else ''))
    line('G0 A0 C0')
