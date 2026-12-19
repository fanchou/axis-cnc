"""Offline AXIS stock-removal plans. Runs with FreeCAD's Python + numpy/shapely.
No CAD slices are ever used as stock. Each layer emits only cutter moves.
"""
import sys
if '--fit' in sys.argv or (__name__=='__main__' and '--generate' not in sys.argv and
                           (len(sys.argv)==1 or 'impeller' in sys.argv)):
    import FreeCAD  # initialize its embedded Python namespace before other globals
from pathlib import Path
import argparse
import hashlib
import json
import math
import struct
import time
import numpy as np
import shapely as sh

ROOT=Path(__file__).resolve().parent/'models'
# Tool diameter, maximum step-down, exact endpoints (including planar terraces).
# Rear is cut FIRST, X is the refixturing axis. The cutter never cuts the plate.
THROUGH=.58
JOBS={
    'gear': (146,146,26,True, [(6,2,[2,2.5,3])],
             [(8,3,[1,8,11,11.5,12]), (2.6,1.6,[26])]),
    'rocker': (159,108,28,False, [(5.8,2,[.5,1,4])],
               [(8,3,[1,3,4,5,6,7,9,11,12]), (5.8,2.5,[14,16,28])]),
    'yoke': (142,96,79,False, [(5.8,2.5,[12])],
             [(12,2.0,[31,48,49,50,51,52,53,54,55,56,57,58,59,60,61,62,63,64,65,66,67]), (8,3,[73])]),
    'barrel': (122,122,73,True, [(5.4,2,[1,3,9])],
               [(7.6,3.5,[1,5,6.5,9,10,12,18,63,64,68])]),
    'impeller': (146,146,39,True, [], [(4,1.5,[1,31,32,39])]),
}

def mesh(path):
    raw=path.read_bytes()
    if len(raw)<84 or 84+50*struct.unpack_from('<I',raw,80)[0]!=len(raw):
        raise ValueError('需使用二进制 STL')
    tri=np.frombuffer(raw,offset=84,dtype=[('n','<3f'),('p','<9f'),('a','<u2')])['p'].reshape(-1,3,3).astype('f8')
    lo,hi=tri.min(axis=(0,1)),tri.max(axis=(0,1))
    tri-=np.array([(lo[0]+hi[0])/2,(lo[1]+hi[1])/2,hi[2]])
    return tri,hashlib.sha256(raw).hexdigest()

def union(tri):
    if not len(tri):
        return sh.Polygon()
    return sh.union_all(sh.polygons(tri[:,:,:2]),grid_size=0.000001).buffer(0)

def projected(tri,z):
    """Clip crossing triangles to the half space Z>=z before projection."""
    work=[]
    flags=tri[:,:,2]>=z
    for count in (1,2):
        sel=flags.sum(axis=1)==count
        t=tri[sel]
        if not len(t):
            continue
        # Orient so a is isolated on one side of the plane.
        i=np.argmax(flags[sel]==(count==1),axis=1)
        a,b,c=(t[np.arange(len(i)),(i+k)%3] for k in range(3))
        def cross(v):
            return a+(v-a)*((z-a[:,2])/(v[:,2]-a[:,2]))[:,None]
        u,v=cross(b),cross(c)
        if count==1:
            work.append(union(np.stack((a,u,v),axis=1)))
        else:
            work.append(union(np.stack((u,b,c,v),axis=1)))
    return sh.union_all(work,grid_size=.000001).buffer(0)

class Shadow:
    """Cumulative upper envelope, including roofs that conceal a cavity below."""
    def __init__(self,tri):
        normal=np.cross(tri[:,1]-tri[:,0],tri[:,2]-tri[:,0])
        self.tri=tri[normal[:,2]>1e-12]
        self.low=self.tri[:,:,2].min(axis=1)
        self.high=self.tri[:,:,2].max(axis=1)
        self.prev=math.inf
        self.full=sh.Polygon()

    def at(self,depth,precision=.002):
        z=-depth+.000015
        assert z<self.prev
        sel=(self.low>=z)&(self.low<self.prev)
        if sel.any():
            self.full=sh.union(self.full,union(self.tri[sel]),grid_size=.000001).buffer(0)
        self.prev=z
        partial=projected(self.tri[(self.low<z)&(self.high>=z)],z)
        area=sh.union(self.full,partial,grid_size=.000001)
        return area.buffer(0).simplify(precision)

def paths(protect,blank,r,ratio=.91,finishing=False,precision=False):
    # Both boundary and step-over points are in tool-CENTRE space. Trace rings
    # clipped to cutter reach. Outside offsets are taken before finishing walls.
    ext=blank.buffer(r*.92,quad_segs=12)
    if precision:
        # Bound sag at an offset corner and reserve room for contour
        # simplification plus five-decimal output. Keep rough offsets cheap.
        ring=protect.buffer(r+.000035,quad_segs=512)
    else:
        ring=protect.buffer(r+(.005 if finishing else .016),quad_segs=80 if finishing else 32)
    if ring.is_empty:
        raise ValueError('切层未覆盖目标')
    out=[]
    for _ in range(256):
        line=sh.intersection(ring.boundary,ext)
        if line.is_empty:
            break
        if line.geom_type=='MultiLineString':
            line=sh.line_merge(line)
        for item in sh.get_parts(line):
            if item.length<.001 or item.geom_type not in ('LineString','LinearRing'):
                continue
            tol=(.000004 if precision else .001) if (finishing or precision) and _==0 else .007
            out.append(item.simplify(tol,preserve_topology=False).coords[:])
        if ext.covered_by(ring):
            break
        ring=ring.buffer(ratio*r,quad_segs=12).simplify(.01)
    else:
        raise ValueError('偏置次数超过上限')
    return out[::-1]

def fingerprint(data):
    value=0xcbf29ce484222325
    for b in data:
        value=((value^b)*0x100000001b3)&0xffffffffffffffff
    return value

def remaining(paths,prior,dia,small):
    # A rest path is redundant only where its ENTIRE cutter disc fits in
    # the union of the prior rough strokes at this level. Conservative
    # polygonal buffers retain borderline regions for a finishing pass.
    if not prior:return paths
    cleared=sh.union_all([sh.LineString(q).buffer(dia/2-.002,quad_segs=20) for q in prior if len(q)>=2])
    safe=cleared.buffer(-small/2-.003,quad_segs=32)
    if safe.is_empty:return paths
    out=[]
    for q in paths:
        if len(q)<2:continue
        for segment in sh.get_parts(sh.LineString(q).difference(safe)):
            if segment.length>.0001:out.append(segment.coords[:])
    return out

def plan(path,spec,finish=0,precision=False):
    tri,sha=mesh(path)
    volume=np.einsum('ij,ij->i',tri[:,0],np.cross(tri[:,1],tri[:,2])).sum()/6
    if volume<0:
        tri=tri[:,::-1]
    w,d,h,is_round,back,front=spec
    blank=sh.Point(0,0).buffer(w/2,quad_segs=180) if is_round else sh.box(-w/2,-d/2,w/2,d/2)
    tools=[]
    nc=['(AXIS offline simulation only)','(CAD SHA256 '+sha+')','G21 G90 G17 G94']
    stats=[]
    def cut(side,tri,stages):
        previous={}
        for turn,(dia,step,ends) in enumerate(stages+([(finish,stages[0][1],stages[0][2])] if finish else [])):
            fine=bool(finish and turn)
            if not turn or fine:
                view=Shadow(tri)
                depth=0
            reach=ends[-1]
            number=len(tools)+1
            tools.append(dict(id=number,diameter=dia,flute=max(dia/2,reach+1),length=max(dia/2+1,reach+8),holder=max(24,dia),teeth=3))
            if fine:nc.append('(REST MILLING)')
            nc.extend([f'(OP {side} D{dia})',f'T{number} M6',f'S{9000 if dia<7 else 6200} M3','M8','G0 Z3'])
            for bottom in ends:
                count=math.ceil((bottom-depth)/step)
                top=depth
                for k in range(1,count+1):
                    depth=round(top+(bottom-top)*k/count,5)
                    precise=precision and (fine or not finish)
                    protect=view.at(depth,.000002 if precise else .0004 if fine else .002)
                    rings=paths(protect,blank,dia/2,THROUGH if back and side=="A" and depth>=h-back[-1][-1][-1] else .91,finishing=fine,precision=precise)
                    if fine:
                        rings=remaining(rings,previous.pop(depth),stages[0][0],dia)
                    elif finish:previous[depth]=rings
                    stats.append(dict(side=side,tool=number,depth=depth,loops=len(rings),line=len(nc)+1))
                    if len(nc)>450000:
                        raise ValueError('刀路过长，请增大刀径或层深')
                    for loop in rings:
                        if len(loop)<2:
                            continue
                        x,y=loop[0]
                        nc.extend([f'G0 X{x:.5f} Y{y:.5f}', f'G1 Z-{depth} F{75 if dia<5 else 130}'])
                        for i,(x,y) in enumerate(loop[1:]):
                            nc.append(f'G1 X{x:.5f} Y{y:.5f}'+(f' F{410 if dia<5 else 620}' if not i else ''))
                        nc.append('G0 Z3')
            nc.extend(['G0 Z25','M9','M5'])
    if back:
        cut('B',tri*[1,-1,-1]-[0,0,h],back)
        nc.extend(['G0 X0 Y0','AXIS_FLIP_X'])
    cut('A',tri,front)
    nc.append('M30')
    if len(nc)>500000 or sum(len(s)+1 for s in nc)>16000000:
        raise ValueError('刀路超过仿真程序容量，请增大层深或刀径')
    setup=dict(width=w,depth=d,height=h,round=is_round,pitch=.25,jaw=0,bonded=True,precise_arcs=True,
               rapid=9000,accel=650,kc=750,density=2.7,tools=tools)
    return dict(setup=setup,code='\n'.join(nc)+'\n',sha256=sha,source_id=fingerprint(path.read_bytes()),layers=stats)

def strategy(tri,w,d,h):
    """Conservative suggestions in the current datum. No part names or CAD metadata."""
    normals=np.cross(tri[:,1]-tri[:,0],tri[:,2]-tri[:,0])
    if np.einsum('ij,ij->',tri[:,0],normals)<0:
        normals=-normals
    area=np.linalg.norm(normals,axis=1)*.5
    unit=normals/np.maximum(2*area[:,None],1e-15)
    nz=unit[:,2]
    z=tri[:,:,2]
    def levels(side):
        flat=(side*nz>.9999999)&(np.ptp(z,axis=1)<.00001)
        depth=(-z[:,0] if side==1 else h+z[:,0])
        values,idx=np.unique(np.round(depth[flat],5),return_inverse=True)
        totals=np.bincount(idx.ravel(),area[flat])
        return [float(v) for v,a in zip(values,totals) if .0001<v<h-.0001 and a>.1]
    front,back=levels(1),levels(-1)
    # A horizontal edge of a vertical triangle identifies a part of a circular
    # rim. Require a complete loop with inward normals, not just a fitted arc.
    walls=tri[np.abs(nz)<.0001]
    vectors=unit[np.abs(nz)<.0001,:2]
    edges=np.roll(walls,-1,axis=1)
    good=(np.abs(edges[:,:,2]-walls[:,:,2])<.000005)
    start,end=walls[good],edges[good]
    inward=vectors[np.nonzero(good)[0]]
    holes={}
    if 12<=len(start)<=300000:
        points,ids=np.unique(np.vstack((start,end)),axis=0,return_inverse=True)
        a,b=ids.reshape(2,-1)
        adjacent={}
        for i,(u,v) in enumerate(zip(a.tolist(),b.tolist())):
            adjacent.setdefault(u,[]).append((v,i))
            adjacent.setdefault(v,[]).append((u,i))
        seen=set()
        for first in adjacent:
            if first in seen: continue
            pending=[first]
            loop=[]
            while pending:
                k=pending.pop()
                if k in seen: continue
                seen.add(k)
                loop.append(k)
                pending.extend(t[0] for t in adjacent[k])
            if len(loop)<12 or any(len(adjacent[u])!=2 for u in loop):continue
            xy=points[loop,:2]
            x,y,c=np.linalg.lstsq(np.c_[2*xy,np.ones(len(xy))],(xy*xy).sum(axis=1),rcond=None)[0]
            r=math.sqrt(max(0.,c+x*x+y*y))
            if r<.05 or max(abs(np.linalg.norm(xy-[x,y],axis=1)-r))>.002:continue
            indices=[i for u in loop for _,i in adjacent[u]]
            vec=[x,y]-(start[indices,:2]+end[indices,:2])/2
            if np.min(np.sum(vec*inward[indices],axis=1))<.94*r:continue
            angles=np.sort(np.arctan2(xy[:,1]-y,xy[:,0]-x))
            if np.diff(np.r_[angles,angles[0]+math.tau]).max()>.55:continue
            holes[(round(float(x),3),round(float(y),3),round(float(r*2),3))]=True
    bore=min((q[2] for q in holes),default=None)
    pitch=next(p for p in (.125,.16,.2,.25) if math.ceil(w/p)*math.ceil(d/p)<=1_500_000)
    dia=10. if h>45 else 6. if min(w,d)>=24 else 4.
    small=0.
    if bore is not None and bore<dia+.1:
        small=next((v for v in (8.,6.,5.,4.,3.,2.,1.5,1.) if v<dia and v<=bore-.08),0.)
    # Deep rear pockets still need the operator's confirmation of bearing area.
    curved=area[(abs(nz)>.001)&(abs(nz)<.99999)].sum()>w*d*.035
    return dict(diameter=dia,step=min(2.,small or dia),pitch=pitch,finish=small,
                rear=max(back,default=0.),front_levels=front,back_levels=back,
                bores=len(holes),bore_min=bore,curved=bool(curved),
                narrow=bool(bore is not None and bore<1.08))

def prepare_import(source,dest):
    """Read a local STEP solid with OCCT or normalize an STL for the Rust engine."""
    if source.stat().st_size>100_000_000:
        raise ValueError('源模型超过 100 MB')
    path=dest/'model.stl'
    if source.suffix.lower() in ('.step','.stp'):
        import FreeCAD
        import Part,MeshPart
        shape=Part.read(str(source))
        if len(shape.Solids)!=1 or not shape.isValid():
            raise ValueError('请导出单个有效的 STEP 实体')
        obj=MeshPart.meshFromShape(Shape=shape.Solids[0],LinearDeflection=.004,
                                   AngularDeflection=.045,Relative=False)
        obj.write(str(path))
    elif source.suffix.lower()=='.stl':
        import FreeCAD
        import Mesh
        obj=Mesh.Mesh(str(source))
        if not obj.isSolid():
            raise ValueError('STL 未闭合，须先修复网格')
        obj.write(str(path))
    else:
        raise ValueError('仅支持 STEP、STP 或 STL')
    if path.stat().st_size>37_500_084:
        raise ValueError('三角面过密，请简化到 75 万面以内')
    tri,sha=mesh(path)
    if not np.isfinite(tri).all():
        raise ValueError('CAD 坐标无效')
    w,d,h=np.ptp(tri,axis=(0,1))
    diameter=float(np.linalg.norm(tri[:,:,:2],axis=2).max())*2
    is_round=diameter<=196 and diameter<1.07*min(w,d)
    if is_round:
        w=d=math.ceil(diameter*1000)/1000
    else:
        w,d=(math.ceil(v*1000)/1000 for v in (w,d))
    if not(5<=w<=192 and 5<=d<=192 and 2<=h<=80 and (is_round or math.hypot(w,d)<=196)):
        raise ValueError('尺寸 %.3f × %.3f × %.3f mm 超出机床或毛坯范围'%(w,d,h))
    return dict(width=w,depth=d,height=float(h),round=bool(is_round),sha256=sha,facets=len(tri),
                boss_count=len(boss_roots(tri)),strategy=strategy(tri,w,d,h))

def boss_roots(tri):
    """Find complete, upward-facing 45 degree annuli between a wall and a deck."""
    n=np.cross(tri[:,1]-tri[:,0],tri[:,2]-tri[:,0])
    if np.einsum('ij,ij->',tri[:,0],n)<0:
        n=-n
    nz=n[:,2]/np.maximum(np.linalg.norm(n,axis=1),1e-15)
    selection=np.flatnonzero(abs(nz-math.sqrt(.5))<.018)
    if not len(selection):
        return []

    # Connect sloping facets across actual shared edges. A mesher may split
    # the cone at intermediate heights or choose different angular stations.
    xyz,idx=np.unique(tri.reshape(-1,3),axis=0,return_inverse=True)
    idx=idx.reshape(-1,3)
    size=len(xyz)
    parent=list(range(len(selection)))
    def group(i):
        while parent[i]!=i:
            parent[i]=parent[parent[i]]
            i=parent[i]
        return i
    rim={}
    for i,(a,b,c) in enumerate(idx[selection].tolist()):
        for u,v in ((a,b),(b,c),(c,a)):
            key=min(u,v)*size+max(u,v)
            other=rim.pop(key,None)
            if other is None:
                rim[key]=i
            else:
                parent[group(i)]=group(other)
    components={}
    for i,k in enumerate(selection):
        components.setdefault(group(i),[]).append(k)
    borders={}
    for edge,i in rim.items():
        borders.setdefault(group(i),[]).append(edge)

    # Verify the neighbouring faces on both rims. This excludes top bevels,
    # bore chamfers and disconnected rings at coincident projected positions.
    def neighbours(wall):
        ids=idx[abs(nz)<.001 if wall else nz>.999999]
        other=np.roll(ids,-1,axis=1)
        edge=np.minimum(ids,other)*size+np.maximum(ids,other)
        flat=abs(xyz[ids,2]-xyz[other,2])<.00001
        if wall:
            flat &= wall*(xyz[np.roll(ids,1,axis=1),2]-xyz[ids,2])>.0001
        return np.unique(edge[flat])
    walls,decks,lower=neighbours(1),neighbours(0),neighbours(-1)

    def ring(edges,neighbours):
        if len(edges)<12 or not np.isin(edges,neighbours,kind='sort').all():
            return
        ids,degree=np.unique(np.r_[edges//size,edges%size],return_counts=True)
        if np.any(degree!=2):
            return
        xy=xyz[ids,:2]
        x,y,b=np.linalg.lstsq(np.c_[2*xy,np.ones(len(ids))],
                              (xy*xy).sum(axis=1),rcond=None)[0]
        r=math.sqrt(max(0.,b+x*x+y*y))
        d=xy-[x,y]
        if r<.1 or np.max(abs(np.linalg.norm(d,axis=1)-r))>.0003:
            return
        # Require one full circumference with a bounded polygon chord error.
        angles=np.sort(np.arctan2(d[:,1],d[:,0]))
        gaps=np.diff(np.r_[angles,angles[0]+math.tau])
        if r*(1-math.cos(gaps.max()/2))>.02:
            return
        return np.array([x,y,r])

    result,rims=[],[]
    for key,edges in borders.items():
        if len(edges)<24:
            continue
        edges=np.asarray(edges,dtype=np.int64)
        z=xyz[edges//size,2]
        top,base=float(z.max()),float(z.min())
        height=top-base
        if height<.05 or np.max(abs(z-xyz[edges%size,2]))>.00001:
            continue
        hi,lo=abs(z-top)<.00001,abs(z-base)<.00001
        if not (hi|lo).all():
            continue
        inner=ring(edges[hi],walls)
        outer=ring(edges[lo],decks)
        into=result
        if inner is None and outer is None:
            inner=ring(edges[hi],decks)
            outer=ring(edges[lo],lower)
            into=rims
        if inner is None or outer is None or np.max(abs(outer-inner-[0,0,height]))>.0003:
            continue
        pts=tri[components[key]].reshape(-1,3)
        e=np.linalg.norm(pts[:,:2]-inner[:2],axis=1)+pts[:,2]-top-inner[2]
        if np.max(abs(e))>.0005:
            continue
        into.append(dict(x=round(float(inner[0]),6),y=round(float(inner[1]),6),
                         radius=round(float(inner[2]),5),top=round(top,5),base=round(base,5)))
    for q in result:
        for rim in rims:
            w=rim['top']-rim['base']
            if (rim['base']>q['top'] and w<=q['top']-q['base']+.0001 and
                abs(rim['radius']+w-q['radius'])<.0003 and
                math.hypot(rim['x']-q['x'],rim['y']-q['y'])<.0003):
                q['rim']=rim
                break
    return sorted(result,key=lambda q:(q['base'],q['x'],q['y']))


def root_clear(tri,q,flat_diameter,*,rim=False):
    """Reject an obstructed full circle, including long facets crossing the ring."""
    c=np.array([q['x'],q['y']])
    top,base,r=q['top'],q['base'],q['radius']
    outside=r+max(flat_diameter,2*(top-base+.1))+.02
    nearby=(tri[:,:,2].max(axis=1)>base+.00001)
    nearby &= (tri[:,:,:2].min(axis=1)<=c+outside).all(axis=1)
    nearby &= (tri[:,:,:2].max(axis=1)>=c-outside).all(axis=1)
    t=tri[nearby]
    if rim:
        # A taller V flank extends inward above this rim. Exclude any
        # overhanging material rather than applying the cylindrical test.
        higher=t[t[:,:,2].max(axis=1)>top+.00001]
        above=sh.convex_hull(sh.linestrings(higher[:,:,:2]))
        if np.any(sh.distance(above,sh.Point(c))<=outside):
            return False
    # On either side of the wall/cone break the admissible inner region
    # is convex. A facet spanning both must also fit at their intersection.
    z=t[:,:,2]
    inside=(np.linalg.norm(t[:,:,:2]-c,axis=2)<=r+np.maximum(0.,top-z)+.0006).all(axis=1)
    for i in range(3):
        u,v=t[:,i],t[:,(i+1)%3]
        cross=inside & ((u[:,2]-top)*(v[:,2]-top)<0)
        a,b=u[cross],v[cross]
        mid=a+(b-a)*((top-a[:,2])/(b[:,2]-a[:,2]))[:,None]
        if np.any(np.linalg.norm(mid[:,:2]-c,axis=1)>r+.0006):
            return False
    other=sh.convex_hull(sh.linestrings(t[~inside,:,:2]))
    return not bool(np.any(sh.distance(other,sh.Point(c))<=outside))


def append_boss_finish(job,tri,roots,pitch,*,precut=False):
    """The last front-side end mill cuts to the tangent, then a V mill forms the root."""
    tools=job['setup']['tools']
    mill=tools[-1]
    groups={}
    skipped=[]
    for q in roots:
        # A 90 degree included angle gives a 45 degree flank. Keep the
        # 0.20 mm tip flat in the tool definition and in the centre offset.
        d=round(2*(q['top']-q['base']+.1),5)
        sweep=mill['diameter']+(q['top']-q['base'] if precut else 0.)
        if not 4*pitch<=d<=25.:
            skipped.append(dict(q,reason='成形刀直径超出网格或刀库范围'))
        elif -(q['base'] if precut else q['top'])>mill['flute'] or not root_clear(tri,q,sweep):
            skipped.append(dict(q,reason='整圈进刀受阻或刃长不足'))
        else:
            q=q.copy()
            rim=q.get('rim')
            if rim:
                envelope=max(d,mill['diameter']+rim['top']-rim['base']) if precut else d
                if not root_clear(tri,rim,envelope,rim=True):
                    q.pop('rim')
            groups.setdefault(d,[]).append(q)
    job['boss_skipped']=skipped
    job['boss_finish']=[]
    if not groups:
        return job
    if len(tools)+len(groups)>64:
        raise ValueError('凸台精修所需刀具超出刀库容量')
    if not job['code'].endswith('M30\n') or not job['setup']['precise_arcs']:
        raise ValueError('凸台精修需要完整的高精度圆弧程序')
    lines=['(BOSS WALL FINISH)','G21 G90 G17 G94','M3 S7200','M8']
    first=job['code'].count('\n')
    def orbit(q,rad,z,feed):
        x,y=q['x']+rad,q['y']
        lines.extend(['G0 Z3',f'G0 X{x:.6f} Y{y:.6f}',f'G1 Z{z:.5f} F80',
                      f'G3 X{x:.6f} Y{y:.6f} I{-rad:.6f} J0 F{feed}','G0 Z3'])
        return first+len(lines)-2
    # Small radial allowances cover chord error and decimal NC rounding.
    # No vertical stock is left at either tangent plane.
    for group in groups.values():
        for q in group:
            q['wall_line']=orbit(q,q['radius']+mill['diameter']/2+.002,q['top'],320)
            if precut:
                # Imported roughing levels need not land on either tangent.
                # Pre-clear each flank before loading the narrow form tool.
                for face in [q]+([q['rim']] if 'rim' in q else []):
                    rise=face['top']-face['base']
                    n=math.ceil(rise/.2-1e-6)
                    for k in range(1,n+1):
                        d=rise*k/n
                        orbit(face,face['radius']+mill['diameter']/2+d+.012,face['top']-d,320)
    lines.extend(['G0 Z25','M9','M5'])
    for diameter,group in sorted(groups.items()):
        i=len(tools)+1
        flute=math.ceil(max(-q['base'] for q in group)+1)
        tools.append(dict(id=i,profile='v',angle=90.,tip=.2,diameter=diameter,
                          flute=flute,length=flute+6,holder=18,teeth=2))
        lines.extend(['(BOSS ROOT FINISH 45 DEG)',f'T{i} M6','M3 S8500','M8'])
        for q in group:
            line=orbit(q,q['radius']+diameter/2+.004,q['base'],230)
            # A shorter top chamfer can use the same point, provided the
            # wider shoulder of the V cutter also clears the neighbouring CAD.
            rim=q.get('rim')
            if rim:
                q['rim_line']=orbit(rim,q['radius']+.1+.004,rim['base'],230)
            job['boss_finish'].append(dict(q,wall_tool=mill['id'],form_tool=i,form_line=line))
        lines.extend(['G0 Z25','M9','M5'])
    job['code']=job['code'][:-4]+'\n'.join(lines+['M30',''])
    if job['code'].count('\n')>500000 or len(job['code'])>16_000_000:
        raise ValueError('凸台精修后刀路超过仿真程序容量')
    return job


def auto_plan(folder,dia,step,rear,pitch,finish=0,boss=False,precision=False):
    info=json.loads((folder/'fit.json').read_bytes())
    w,d,h,rnd=(info[k] for k in ('width','depth','height','round'))
    if not(1<=dia<=25 and .25<=step<=dia and 0<=rear<h and .025<=pitch<=1 and 4*pitch<=dia):
        raise ValueError('请检查刀径、层深、翻面深度和采样间距')
    if finish and not max(1.,4*pitch,step)<=finish<dia:
        raise ValueError('清根刀直径应小于粗刀，且至少为层深和 4 倍采样间距中的较大值')
    if math.ceil(w/pitch)*math.ceil(d/pitch)>1_600_000:
        raise ValueError('网格超过 160 万列，请增大采样间距')
    path=folder/'model.stl'
    tri,sha=mesh(path)
    if sha!=info['sha256']:
        raise ValueError('源模型已变更，请重新打开')
    # Include planar terraces even if a constant step-down would miss them.
    def stage(z,end):
        levels=z[np.ptp(z,axis=1)<1e-6,0]
        ends=[]
        for v in sorted(set(np.round(levels,5))):
            if .0001<v<end-.0001 and (not ends or v>ends[-1]+.0001):
                ends.append(float(v))
        if len(ends)+math.ceil(end/step)>250:
            raise ValueError('层数超过 250，请简化模型或增大层深')
        return [(dia,step,ends+[end])]
    back=stage(h+tri[:,:,2],rear) if rear else []
    job=plan(path,(w,d,h,rnd,back,stage(-tri[:,:,2],h)),finish,precision)
    job['setup']['pitch']=pitch
    if boss:
        append_boss_finish(job,tri,boss_roots(tri),pitch,precut=True)
    return job

def cli():
    parser=argparse.ArgumentParser()
    parser.add_argument('--fit',type=Path)
    parser.add_argument('--out',type=Path)
    parser.add_argument('--finish',type=float,default=0.)
    parser.add_argument('--boss-finish',action='store_true')
    parser.add_argument('--precision',action='store_true')
    parser.add_argument('--generate',nargs=4,type=float,metavar=('D','AP','BACK','PITCH'))
    parser.add_argument('keys',nargs='*')
    args=parser.parse_args()
    if args.fit or args.generate:
        try:
            if args.fit:
                data=prepare_import(args.fit,args.out)
                name='fit.json'
            else:
                data=auto_plan(args.out,*args.generate,finish=args.finish,boss=args.boss_finish,precision=args.precision)
                name='cam.json'
            (args.out/name).write_text(json.dumps(data,separators=(',',':')),encoding='utf8')
        except Exception as e:
            (args.out/'error.txt').write_text(str(e),encoding='utf8')
            raise
        return
    from rest_cam import apply
    for key in args.keys or JOBS:
        t=time.monotonic()
        dest=ROOT/key
        result=apply(key,plan(dest/(key+'.stl'),JOBS[key]))
        (dest/'cam.json').write_text(json.dumps(result,separators=(',',':')),encoding='utf8')
        print(key,len(result['code'].splitlines()),'lines',len(result['layers']),'layers',round(time.monotonic()-t,2),'s',flush=True)

if __name__=='__main__':
    cli()
