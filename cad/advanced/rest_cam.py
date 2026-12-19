"""Finishing operations for the catalog. Offline simulation only, millimetres.
Regenerate the underlying roughing job first with solid_cam.py. The side
passes use the optional ±90 degree machine, never override the standard one.
"""
from math import sin,cos,pi,tau,sqrt,ceil,acos,atan2,hypot
from pathlib import Path
import json
import numpy as np
import shapely as sh
import solid_cam as cam

PARAMS=json.loads((Path(__file__).parent/'designs.json').read_bytes())

class Operations:
    def __init__(self,job):
        self.setup=job['setup']
        self.lines=[]
        self.record=[]
    def start(self,label,diameter,flute,length,ball=False):
        self.record.append(dict(name=label,offset=len(self.lines)))
        tools=self.setup['tools']
        i=len(tools)+1
        tools.append(dict(id=i,diameter=diameter,flute=flute,length=length,
                          holder=22,ball=ball,teeth=2))
        self.lines.extend([f'({label})',f'T{i} M6','M3 S7200','M8'])
    def end(self):
        self.lines.extend(['G0 Z25','M9','M5'])
    def tilt(self,sign):
        # Index with the tip outside the part. C indexes about the blank
        # centre before A moves. The return goes through the same safe pose.
        self.setup['drive']={'full_tilt':True}
        self.lines.extend(['G0 X0 Y0 Z8',f'G0 C{90*sign}',f'G0 X{62*sign}','G0 A90'])
    def level(self,sign):
        self.lines.extend([f'G0 X{62*sign} Y0 Z8','G0 A0','G0 X0','G0 C0'])
    def contours(self,key,diameter,levels,fill=(),back=False):
        # Compute the roof seen by this tool, including the stock hidden by
        # earlier terraces. The small positive margin covers tessellation of
        # the offset and simplification, even where a shadow curve is concave.
        path=cam.ROOT/key/(key+'.stl')
        tri,_=cam.mesh(path)
        h=self.setup['height']
        if back:
            tri=tri*[1,-1,-1]-[0,0,h]
        if np.einsum('ij,ij->i',tri[:,0],np.cross(tri[:,1],tri[:,2])).sum()<0:
            tri=tri[:,::-1]
        w,d=self.setup['width'],self.setup['depth']
        r=diameter/2
        blank=sh.Point(0,0).buffer(w/2,quad_segs=180) if self.setup['round'] else sh.box(-w/2,-d/2,w/2,d/2)
        ext=blank.buffer(r*.95)
        shadow=cam.Shadow(tri)
        self.start('REST CONTOUR '+('B' if back else 'A'),diameter,max(levels)+1,max(levels)+8)
        for depth in sorted(set(levels)):
            if key=='impeller':
                margin,res,grid,eps=.009,30,.0015,.005
            else:
                margin,res,grid,eps=.0022,76,.00032,.00082
            poly=shadow.at(depth,grid)
            envelope=poly.buffer(r+margin,quad_segs=res)
            if depth in fill:
                curves=cam.paths(poly,blank,r,.67)
            else:
                curves=[]
            route=sh.intersection(envelope.boundary,ext)
            for curve in sh.get_parts(sh.line_merge(route)):
                if curve.length>.002:
                    curves.append(curve.simplify(eps,preserve_topology=False).coords[:])
            for coords in curves:
                if len(coords)<2:
                    continue
                x,y=coords[0]
                self.lines.extend([f'G0 X{x:.5f} Y{y:.5f}',f'G1 Z-{depth:.5f} F80'])
                for i,(x,y) in enumerate(coords[1:]):
                    self.lines.append(f'G1 X{x:.5f} Y{y:.5f}'+(' F390' if i==0 else ''))
                self.lines.append('G0 Z3')
        self.end()
    def yoke(self,p):
        xs=(p['ear_spacing']+p['ear_t'])/2
        z=p['axis_z']-self.setup['height']
        half=p['journal_d']/2
        bore=xs-p['ear_t']-.35
        line=self.lines.append
        def ring(s,x,y,zc,radius,step):
            n=max(28,ceil(pi*sqrt(radius/.006)))
            line(f'G1 X{s*x:.5f} F90')
            for r in np.linspace(0,radius,ceil(radius/step)+1)[1:]:
                for a in np.linspace(0,tau,n+1):
                    line(f'G1 Y{y+r*cos(a):.5f} Z{zc+r*sin(a):.5f} F280')
            line(f'G1 Y{y:.5f} Z{zc:.5f}')
        self.start('INDEX JOURNAL AND BEARING SEAT',10,23,110)
        for s in (1,-1):
            self.tilt(s)
            # Machine the R31 crown and its two tangent legs in the YZ
            # plane. Preserve clearance above the base and the root ribs.
            dy=p['axis_z']-(p['base']-1)
            angle=atan2(-dy,39)+acos(31/hypot(39,dy))
            for x,inset in [(xs-p['ear_t']-.2,0)]+[(xs-1.2+d,d) for d in (.25,.5,.75,1.)]:
                radius=31+5+.038-inset
                z0=z-25
                y0=(radius+25*sin(angle))/cos(angle)
                line(f'G0 Y{y0+3:.5f} Z{z0}')
                line(f'G1 X{s*x:.5f} F120')
                line(f'G1 Y{y0:.5f} F240')
                for a in np.linspace(angle,pi-angle,201):
                    line(f'G1 Y{radius*cos(a):.5f} Z{z+radius*sin(a):.5f}')
                line(f'G1 Y{-y0:.5f} Z{z0}')
                line(f'G1 Y{-y0-3:.5f}')
                line(f'G1 X{s*62} F350')
            line(f'G0 Y0 Z{z}')
            line(f'G0 X{s*(xs+2)}')
            for x in (xs-4,xs-8,xs-12,bore):
                ring(s,x,0,z,half-5-.025,4.2)
            line(f'G1 X{s*(xs-4)} F180')
            ring(s,xs-4,0,z,half-.025,4.2)
            for shift in (.25,.5,.75):
                ring(s,xs-.9+shift,0,z,half+shift-.03,17)
            line(f'G1 X{62*s} F350')
            self.level(s)
        self.end()
        self.start('INDEX SIX CAP HOLES AND COUNTERBORES',4.56,23,110)
        for s in (1,-1):
            self.tilt(s)
            for a in np.arange(6)*tau/6+pi/6:
                y=25*cos(a)
                h=z+25*sin(a)
                line(f'G0 Y{y:.5f} Z{h:.5f}')
                line(f'G0 X{(xs+2)*s}')
                for depth in (4,8,12,p['ear_t']+.35):
                    line(f'G1 X{(xs-depth)*s} F60')
                    line(f'G1 X{(xs-depth+1)*s} F180')
                ring(s,xs-3.1,y,h,3.65-2.28-.025,1.5)
                line(f'G1 X{62*s} F300')
            self.level(s)
        self.end()
    def barrel(self,p):
        # The plunge of a closed groove can detach a sliver where two cuts
        # meet. Instead ramp radially over three continuous revolutions, then
        # finish the root and widen both flanks without breaking contact.
        outer=p['diameter']/2
        inner=outer-p['slot_depth']
        root=inner+.018
        z=(p['body_h']+p['base'])/2-self.setup['height']
        amp=p['lift']/2
        cycles=p['cycles']
        r=3.6
        self.start('ROTARY RADIAL CAM GROOVE',2*r,15,110)
        self.tilt(1)
        line=self.lines.append
        line(f'G0 Z{z+amp*sin(.25):.5f}')
        line(f'G0 X{outer+2}')
        # At tangential coordinate u on the cutter disk, the groove phase
        # differs by cycles * atan2(u,radius). Intersect all admissible
        # cutter-centre heights. Also bound the shank out to the outer wall.
        u=np.linspace(-r,r,161)
        reach=np.sqrt(np.maximum(0.,r*r-u*u))
        def limits(radius,phase):
            end=cycles*np.arctan2(u,outer)
            start=cycles*np.arctan2(u,radius)
            lo=np.minimum(end,start)+phase
            hi=np.maximum(end,start)+phase
            f,g=np.sin(lo),np.sin(hi)
            # Include exact extrema interior to the radial interval.
            high=np.where(np.ceil((lo-pi/2)/tau)<=np.floor((hi-pi/2)/tau),1.,np.maximum(f,g))
            low=np.where(np.ceil((lo+pi/2)/tau)<=np.floor((hi+pi/2)/tau),-1.,np.minimum(f,g))
            margin=.024
            bottom=np.max(amp*high+reach)-p['slot_h']/2+margin
            top=np.min(amp*low-reach)+p['slot_h']/2-margin
            if top<=bottom:
                raise ValueError('当前刀具无法进入凸轮槽')
            return bottom,top
        for i in range(10*720+1):
            turns=i/720
            a=tau*turns
            phase=cycles*a+.25
            radius=max(root,outer+.25-(outer+.25-root)*turns/3)
            w=turns-4
            k=max(0,min(w,1,3-w))-max(0,min(w-3,1,6-w))
            low,high=limits(radius,phase)
            height=z+(high+low)/2+k*(high-low)/2
            line(f'G1 X{radius*cos(a):.5f} Y{radius*sin(a):.5f} Z{height:.5f} C{90-i*.5:.3f} F370')
        line('G1 X62 F160')
        self.level(1)
        self.end()

def blade_paths(key,theta,azimuth,step=.5,diameter=3.8):
    tri,_=cam.mesh(cam.ROOT/key/(key+'.stl'))
    # Local x points toward the tilted spindle. Projection along the spindle
    # makes the flat mill a circle in the plane (x cos A - z sin A, y).
    a=theta*pi/180
    phi=azimuth*pi/180
    dx=np.array([cos(phi),sin(phi)])
    dy=np.array([-sin(phi),cos(phi)])
    co,si=cos(a),sin(a)
    u=tri[:,:,:2]@dx
    v=tri[:,:,:2]@dy
    z=tri[:,:,2]
    r=diameter/2
    shadow=cam.Shadow(np.stack((co*u-si*z,v,z),axis=2))
    # The 40-degree repeating sector is expanded transversely before
    # clipping. No triangle is used as stock, only to bound tip motion.
    passes=[]
    for d in np.arange(32%step if 32%step else step,32.01,step):
        env=shadow.at(d)
        if d<12:continue
        boundary=env.buffer(r+.065,quad_segs=32).boundary
        bottom=-d+r*si
        # The workpiece contact radius increases as the blade curves away.
        def pos(rad,off):
            t=(rad-18.6)/51.4
            a=pi/180*(9-58*(.45*t+.55*t*t)+off)
            xy=np.array([cos(a),sin(a)])*rad
            return (co*(xy@dx)-si*bottom,xy@dy)
        radii=np.linspace(18,71.5,32)
        window=sh.Polygon([pos(rad,off) for off,rs in [(0,radii),(45,radii[::-1])] for rad in rs])
        for path in sh.get_parts(sh.line_merge(boundary.intersection(window))):
            if path.length<.4: continue
            xy=np.asarray(path.simplify(.018,preserve_topology=False).coords)
            planes=(xy[:,0]+si*bottom)/co
            points=planes[:,None]*dx+xy[:,1:]*dy
            # tip follows the axis to retract, keeping the shank in the cut
            route=np.vstack(([*(points[0]+dx*(4-bottom)*si/co),4],np.c_[points,np.full(len(points),bottom)],[*(points[-1]+dx*(4-bottom)*si/co),4]))
            passes.append(route)
    return passes

def blades(ops,key,theta=28,azimuth=55):
    paths=blade_paths(key,theta,azimuth)
    ops.start('INCLINED BLADE CHANNEL REST',3.8,54,65)
    line=ops.lines.append
    for i in range(9):
        c=90-azimuth-i*40
        t=i*40*pi/180
        rot=np.array([[cos(t),sin(t)],[-sin(t),cos(t)]])
        line('G0 X0 Y0 Z8')
        line(f'G0 A{theta} C{c}')
        for route in paths:
            # The projected surface protects the hub shoulder. Allow the
            # inclined pass into the leading channel down to the hub radius.
            xy=route[1:-1,:2]@rot
            z=round(route[1,2],5)
            outside=np.linalg.norm(xy,axis=1)>=PARAMS[key]['hub_d']/2
            transitions=np.flatnonzero(np.diff(np.r_[False,outside,False]))
            for start,end in transitions.reshape(-1,2):
                if end-start<2: continue
                points=np.round(xy[start:end],5)
                shift=(4-z)*np.tan(theta*pi/180)*np.array([sin(c*pi/180),cos(c*pi/180)])
                x,y=points[0]+shift
                line(f'G0 X{x:.5f} Y{y:.5f} Z4.00000')
                for n,(x,y) in enumerate(points):
                    feed=' F120' if n==0 else ' F320' if n==1 else ''
                    line(f'G1 X{x:.5f} Y{y:.5f} Z{z:.5f}{feed}')
                x,y=points[-1]+shift
                line(f'G1 X{x:.5f} Y{y:.5f} Z4.00000')
        line('G0 Z8')
        line('G0 X0 Y0')
    line('G0 A0 C0')
    ops.end()

def apply(key,job):
    ops=Operations(job)
    if key=='gear':
        ops.contours(key,2.,[1,8,11,11.25,11.5,11.75,12,12.75,14,18,22,26])
    if key=='rocker':
        ops.contours(key,4.,[.25,.5,.75,1,3,4,4.5,5,6,6.5,7,9,11,11.2,11.4,11.6,11.8,12,14,16,19,23,28])
    if key=='yoke':
        mesh,_=cam.mesh(cam.ROOT/key/(key+'.stl'))
        height=round(float(-mesh[:,:,2].min()),5)
        shelves=[height-PARAMS[key]['base'],height-PARAMS[key]['base']+6]
        ops.contours(key,8.,[1,3,6,10,15,20,25,31,40,50,60,*shelves],shelves)
    if key=='impeller':
        ops.contours(key,3.5,[i/3 for i in range(1,97)]+[32.7,33,39])
        blades(ops,key)
        from blade_cam import add_finish
        add_finish(ops)
    if key=='yoke': ops.yoke(PARAMS[key])
    if key=='barrel':
        ops.contours(key,7.6,[.25,.5,.75,1,5,5.5,6,6.5,9,9.5,10,12,18,63,63.5,64,65,68])
        ops.barrel(PARAMS[key])
    assert job['code'].endswith('M30\n')
    job['finish']=ops.record
    job['code']=job['code'][:-4]+'\n'.join(ops.lines+['M30',''])
    if key=='rocker':
        tri,_=cam.mesh(cam.ROOT/key/(key+'.stl'))
        cam.append_boss_finish(job,tri,cam.boss_roots(tri),job['setup']['pitch'])
    from edge_cam import finish_edges
    return finish_edges(key,job)

