"""FreeCAD second stage. Invoked from build.py in a fresh Python process."""
import FreeCAD as App
from FreeCAD import Vector as V
import Part
import Mesh
import MeshPart
from math import atan2, acos, cos, sin, tan, pi, radians, sqrt, hypot, tau
import json
import shutil
import sys
from pathlib import Path
from build import DESIGNS, HERE, MODELS, plate_bolts, yoke_bolts, rocker_points

O = V()
Z = V(0, 0, 1)
X = V(1, 0, 0)


def cyl(r, z, h, x=0, y=0):
    return Part.makeCylinder(r, h, V(x, y, z))


def box(w, d, z, h, x=0, y=0):
    return Part.makeBox(w, d, h, V(x-w/2, y-d/2, z))


def pc(r, a, z=0):
    return V(r*cos(a), r*sin(a), z)


def arc(a, b, c):
    return Part.Arc(a, b, c).toShape()


def spline(points, periodic=False):
    curve = Part.BSplineCurve()
    curve.interpolate(Points=points, PeriodicFlag=periodic)
    return curve.toShape()


def prism(edges, vec):
    return Part.Face(Part.Wire(edges)).extrude(vec)


def path_prism(points, vec):
    return Part.Face(Part.makePolygon(points+[points[0]])).extrude(vec)


def rr(w, d, r, z, h, x=0, y=0):
    b = box(w, d, z, h, x, y)
    return b.makeFillet(r, [e for e in b.Edges if e.BoundBox.ZLength > h-.01])


def pattern(shape, n, angle=0):
    pieces = []
    for i in range(n):
        piece = shape.copy()
        piece.rotate(O, Z, angle+360*i/n)
        pieces.append(piece)
    return pieces


def ring(ro, ri, z, h):
    return cyl(ro, z, h).cut(cyl(ri, z-1, h+2))


def section_turn(points):
    pts = [V(r, 0, z) for r,z in points]
    return Part.Face(Part.makePolygon(pts+[pts[0]])).revolve(O,Z,360)


def combine(objects):
    if not isinstance(objects, list):
        return objects
    return Part.makeCompound(objects) if len(objects)>1 else objects[0]


class Model:
    def __init__(self, key, root):
        self.key = key
        self.p = p = DESIGNS[key]
        self.dest = MODELS / key
        self.root = root
        self.doc = App.newDocument('AX5_' + key)
        self.doc.Label = p['title']
        base = Part.read(str(self.dest / 'base.step'))
        assert base.isValid() and len(base.Solids) == 1
        if 'length' in p:
            base.translate(V(-p['length']/2,-p['width']/2,0))
        self.top = self.object('01  基体与初始孔系 · text2CAD', base)
        self.seq = 1
        self.probes = []
        self.extra = {}

    def object(self, label, shape):
        f = self.doc.addObject('Part::Feature', 'Geometry')
        f.Label, f.Shape = label, shape
        return f

    def operation(self, label, tool, add=False, refine=True):
        self.seq += 1
        print(f'{self.key} {self.seq} {label}', flush=True)
        if isinstance(tool, Part.Shape) or isinstance(tool,list):
            tool = self.object('轮廓 · '+label,combine(tool))
        op = 'Fuse' if add else 'Cut'
        f = self.doc.addObject('Part::'+op, op)
        f.Label = f'{self.seq:02d}  {label}'
        f.Base, f.Tool, f.Refine = self.top, tool, refine
        self.top.Visibility = tool.Visibility = False
        self.doc.recompute()
        self.top = f
        if f.Shape.isNull() or not f.isValid() or len(f.Shape.Solids)!=1:
            raise ValueError((label, f.State, len(f.Shape.Solids)))
        return f

    def cut(self, label, obj, refine=True):
        return self.operation(label, obj, False, refine)

    def fuse(self, label, obj, refine=True):
        return self.operation(label, obj, True, refine)

    def keyway(self, w, r, h, reach):
        self.cut('平键槽',box(w, r+reach, -1, h+2, y=(r+reach)/2))

    def drill(self, name, r, z0, z1, x=0, y=0):
        t = self.doc.addObject('Part::Cylinder','Bore')
        t.Label, t.Radius, t.Height = '孔径 · '+name, r, z1-z0
        t.Placement = App.Placement(V(x,y,z0), App.Rotation())
        self.cut(name, t)

    def bore_chamfer(self, r, ztop, v=1):
        self.cut('轴孔两端倒角', [Part.makeCone(r+v+.5, r-.2, v+.7, V(0,0,-.5)),
                                   Part.makeCone(r-.2,r+v+.5,v+.7,V(0,0,ztop-v-.2))])

    def check(self, name, pt, inside):
        self.probes.append((name,list(pt),inside))

    def inspect(self, shape, stage):
        assert len(shape.Solids)==1 and shape.Solids[0].isClosed() and shape.isValid(), stage
        assert shape.Volume > 0
        for name, pt, inside in self.probes:
            assert shape.Solids[0].isInside(V(*pt),.00001,False)==inside, (stage,name,pt,inside)

    def save(self):
        self.doc.recompute()
        main = self.top
        main.Visibility = True
        main.Label = main.Label + '  ｜  ' + self.p['title']
        assert all(o.isValid() for o in self.doc.Objects)
        shape = main.Shape.copy()
        self.inspect(shape, 'initial')
        m = self.key
        tmp = self.root / (m+'.FCStd')
        self.doc.saveAs(str(tmp))
        name = main.Name
        App.closeDocument(self.doc.Name)
        doc = App.openDocument(str(tmp))
        doc.recompute()
        restored = doc.getObject(name).Shape
        self.inspect(restored, 'FCStd')
        assert abs(restored.Volume-shape.Volume) < .001
        print(f'{m}: STEP readback',flush=True)
        step = self.root / (m+'.step')
        restored.exportStep(str(step))
        rb = Part.read(str(step))
        self.inspect(rb, 'STEP')
        diff = abs(shape.Volume-rb.Volume)
        assert diff / shape.Volume < 1e-5, (shape.Volume, rb.Volume)
        b = rb.optimalBoundingBox(False)
        stl = self.root / (m+'.stl')
        linear,angular=(.0001,.008) if self.key=='plate' else (.015,.1)
        mesh_source=rb
        if self.key=='plate':
            # Long skinny facets along the channels amplify barycentric tolerances
            # at the lips. Partition the surface without changing the CAD solid.
            def panel(a,b):
                a,b=V(*a),V(*b)
                v=V(0,0,self.p['base']+4)
                return Part.Face(Part.makePolygon([a,b,b+v,a+v,a]))
            grid=[panel((x,-60,-2),(x,60,-2)) for x in (-45.5,-15.5,15.5,45.5)]
            grid+=[panel((-90,y,-2),(90,y,-2)) for y in (-21,0,21)]
            split,_=rb.Solids[0].generalFuse(grid)
            mesh_source=split.Solids[0].fuse(split.Solids[1:])
            self.inspect(mesh_source,'partitioned surface')
            assert abs(mesh_source.Volume-rb.Volume)<.0001
            self.extra['stl_partition_faces']=len(mesh_source.Faces)
        mesh = MeshPart.meshFromShape(Shape=mesh_source,LinearDeflection=linear,AngularDeflection=angular,Relative=False)
        mesh.write(str(stl))
        test = Mesh.Mesh(str(stl))
        print(f'{m}: STL validation {test.CountFacets}',flush=True)
        assert test.isSolid() and test.countComponents()==1, (test.isSolid(), test.countComponents())
        assert not test.hasSelfIntersections(), len(test.getSelfIntersections())
        assert abs(test.Volume-rb.Volume) / rb.Volume < .002, test.Volume
        report = dict(model=m,title=self.p['title'],unit='mm',feature_stages=self.seq,
                      fcstd_reload=True,step_reload=True,closed=True,solid_count=1,valid=True,
                      faces=len(rb.Faces),size=[round(v,4) for v in (b.XLength,b.YLength,b.ZLength)],
                      volume_mm3=round(rb.Volume,5),step_volume_delta_mm3=round(diff,7),
                      stl_linear_deflection_mm=linear,stl_angular_deflection_rad=angular,
                      stl_triangles=test.CountFacets,stl_solid=True,stl_connected_components=1,
                      stl_self_intersections=False,stl_volume_mm3=round(test.Volume,4),
                      solid_probes=[dict(feature=n,xyz=pt,material=flag) for n,pt,flag in self.probes])
        report.update(self.extra)
        App.closeDocument(doc.Name)
        for f in [tmp,step,stl]:
            shutil.copy(f, self.dest / f.name)
        (self.dest / 'check.json').write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n',encoding='utf8')


def plate(m,p):
    h = p['base']
    a,b = p['length']/2, p['width']/2
    # Prepared stock for the separate plate trial, before any drilling or milling.
    preform = rr(a*2,b*2,8,0,h)
    stock_mesh=MeshPart.meshFromShape(Shape=preform,LinearDeflection=.0001,AngularDeflection=.008,Relative=False)
    assert stock_mesh.isSolid()
    stock_mesh.write(str(m.dest/'preform.stl'))
    preform.exportStep(str(m.dest/'preform.step'))
    m.cut('R8 外廓圆角',box(2*a+4,2*b+4,-1,h+2).cut(rr(2*a,2*b,8,-2,h+5)))
    m.cut('安装螺钉沉台', [cyl(4.8,h-5,6,x,y) for x,y in plate_bolts()])
    m.cut('密封圈槽',rr(134,81,10.5,h-p['seal_depth'],4).cut(rr(128,75,7.5,h-3,6)))
    n, pitch, w = p['lanes'],p['pitch'],p['slot_w']
    assert n%2==0 and 0<w<pitch
    # Closed exact line and circular-arc boundary for a continuous serpentine.
    z = h-p['slot_depth']
    y0 = -(n-1)*pitch/2
    path=[]
    for side in (-1,1):
        edges=[]
        for i in range(n):
            q = 1 if i%2==0 else -1
            y = y0+i*pitch
            start, stop = -q*52, q*52
            if i==0: start=-56
            if i==n-1: stop=-56
            offset = q*side*w/2
            tip = V(stop,y+offset,z)
            edges.append(Part.makeLine(V(start,y+offset,z),tip))
            if i!=n-1:
                edges.append(arc(tip,V(stop+q*(pitch/2-offset),y+pitch/2,z),
                                 V(stop,y+pitch-offset,z)))
        if side==1:
            for e in edges[::-1]:
                e.reverse()
                path.append(e)
        else:
            path=edges
        yy = -y0 if side==-1 else y0
        path.append(arc(V(-56,yy-side*w/2,z),V(-56-w/2,yy,z),V(-56,yy+side*w/2,z)))
    m.cut('连续蛇形铣槽', prism(path,V(0,0,h+1-z)))
    m.cut('进出口集液沉腔',[cyl(5.6, z-1, h-z+2, -56,v) for v in (y0,-y0)])
    m.check('密封槽外侧至螺孔之间',(67.8,16,h-1),True)
    m.check('回转弯头与密封槽之间',(63,y0+pitch/2,h-1),True)
    m.check('端口贯穿',(-56,y0,1),False)
    for i in range(n):
        m.check(f'流道 {i+1}',(0,y0+i*pitch,z+1),False)
        if i<n-1:
            m.check(f'筋 {i+1}',(0,y0+(i+.5)*pitch,z+1),True)
    m.check('槽底',(0,y0,z-.1),True)
    m.check('密封槽',(0,39,h-.15),False)
    m.check('密封槽底',(0,39,h-p['seal_depth']-.1),True)


def main():
    slug, folder = sys.argv[1:]
    root = Path(folder)
    if slug == 'catalog':
        catalog(root)
        return
    m = Model(slug, root)
    globals()[slug](m, m.p)
    m.save()


def impeller(m, p):
    h, rh, r0, H = p['base'],p['hub_d']/2,p['bore']/2,p['hub_h']
    R = p['diameter']/2
    n = p['pairs']
    m.cut('轮盘上下倒角',section_turn([(R-1,0),(R-2,-1),(R+2,-1),(R+2,h+1),
                                        (R-1.7,h+1),(R,h-.7),(R,1)]))
    # Bell-shaped hub. The root extends below the surface of the backplate.
    hub = section_turn([(r0,h-1),(rh+8,h-1),(rh+8,h),(rh,h+6),
                        (rh-3,H-6),(rh-4.5,H),(r0,H)])
    m.fuse('锥台与轴颈',hub)
    m.bore_chamfer(r0,H,.65)
    m.keyway(5,r0,H,2.3)
    start = rh+1.6
    end = p['blade_tip_r']
    def blade(short):
        profiles=[]
        for i in range(13):
            u = i/12
            t = .37+.63*u if short else u
            r = start + (end-start)*t
            angle = radians(9-p['sweep_deg']*(.45*t+.55*t*t))
            radial = pc(r,angle)
            tangent = pc(1,angle+pi/2)
            z0 = h-.7
            z1 = h+8+(H-h-9)*((1-t)**2.35)
            if short:
                z1 -= 1.3*(1-u)**2
            w = 3.3-1.4*t - (.3 if short else 0)
            skew = r*tan(radians(p['lean_deg']*(1-.76*t)))
            def point(v, sign):
                offset = (v*(1.28-.28*v))*skew + sign*w*(.5-.16*v)
                return radial + tangent*offset + V(0,0,z0+(z1-z0)*v)
            edges=[Part.makeLine(point(0,-1),point(0,1)),
                   spline([point(v/4,1) for v in range(5)]),
                   Part.makeLine(point(1,1),point(1,-1)),
                   spline([point(1-v/4,-1) for v in range(5)])]
            profiles.append(Part.Wire(edges))
        solid = Part.makeLoft(profiles,True,False,False,4)
        assert solid.isValid() and solid.Volume>0
        return solid
    m.fuse('扭曲主叶片 · 径向 13 截面放样', pattern(blade(False), n), False)
    m.fuse('分流叶片 · 半节距交错阵列', pattern(blade(True),n,180/n),False)
    m.check('轮毂',(11,0,H-1),True)
    m.check('键槽',(0,r0+1,H/2),False)
    m.check('轮盘',(R-4,0,3),True)
    m.check('轴孔',(0,0,2),False)
    for short in (True,False):
        t=.685 if short else .5
        r=start+(end-start)*t
        a=radians(9-p['sweep_deg']*(.45*t+.55*t*t))
        z1=h+8+(H-h-9)*((1-t)**2.35)-(.325 if short else 0)
        for i in range(n):
            ang = a+tau*(i+(.5 if short else 0))/n
            center = pc(r,ang,(z1+h-.7)/2)+pc(.57*r*tan(radians(p['lean_deg']*(1-.76*t))),ang+pi/2)
            m.check(('分流' if short else '主叶')+str(i+1),center,True)


def gear(m,p):
    count,mod,pa=p['teeth'],p['module'],radians(p['pressure_deg'])
    rp,ra,rf=mod*count/2, mod*(count+2)/2, mod*(count-2.5)/2
    rb = rp*cos(pa)
    h, H, r, hub = p['width'], p['boss_h'], p['bore']/2,p['boss_d']/2
    assert rf<rb and ra>rb
    # Standard unshifted involute flanks. Independent spline interpolation on
    # either side, a circular tip, short radial transitions to the filleted root.
    a = pi/(2*count) + tan(pa)-pa
    umax = sqrt((ra/rb)**2-1)
    def flank(sign):
        pts=[]
        for k in range(25):
            u=.002+(umax-.002)*k/24
            pts.append(pc(rb*sqrt(1+u*u), sign*(a-u+atan2(u,1))))
        return pts
    lo,hi=flank(-1),flank(1)
    v,w=pc(rf-1,-a),pc(rf-1,a)
    tooth = prism([Part.makeLine(v,lo[0]), spline(lo), arc(lo[-1],pc(ra,0),hi[-1]),
                   spline(hi[::-1]),Part.makeLine(hi[0],w),Part.makeLine(w,v)],V(0,0,h))
    m.fuse('渐开线外齿 · 齿顶圆弧',pattern(tooth,count))
    root_edges = [e for e in m.top.Shape.Edges if e.BoundBox.ZLength>h-.1
                  and abs(hypot(e.CenterOfMass.x,e.CenterOfMass.y)-rf)<.001]
    assert len(root_edges)==2*count
    fillet = m.doc.addObject('Part::Fillet','RootFillet')
    fillet.Base=m.top
    fillet.Edges=[(i+1,.75,.75) for i,e in enumerate(m.top.Shape.Edges)
                  if e.BoundBox.ZLength>h-.1 and abs(hypot(e.CenterOfMass.x,e.CenterOfMass.y)-rf)<.001]
    m.top.Visibility=False
    m.seq+=1
    fillet.Label=f'{m.seq:02d}  齿根过渡圆角 R0.75'
    m.doc.recompute()
    m.top=fillet
    assert fillet.isValid() and fillet.Shape.isValid()
    m.cut('腹板双面车薄', [section_turn([(hub,-1),(rf-6,-1),(rf-6,2),(rf-7,3),(hub+1,3),(hub,2)]),
                           section_turn([(hub,h+1),(rf-6,h+1),(rf-6,h-3),(rf-7,h-4),(hub+1,h-4),(hub,h-3)])])
    m.fuse('带肩轴套',section_turn([(r,h-1),(hub,h-1),(hub,H-1),(hub-1,H),(r,H)]))
    m.bore_chamfer(r,H)
    m.keyway(8,r,H,3.3)
    n=p['windows']
    angle=pi/n*.69
    A,B=hub+6,rf-11
    u,v,w,q=pc(A,-angle,-1),pc(B,-angle,-1),pc(B,angle,-1),pc(A,angle,-1)
    t=prism([Part.makeLine(u,v),arc(v,pc(B,0,-1),w),Part.makeLine(w,q),arc(q,pc(A,0,-1),u)],
              V(0,0,h+2))
    t=t.makeFillet(4,[e for e in t.Edges if e.BoundBox.ZLength>h])
    m.cut('扇形减重窗 · R4 过渡', pattern(t,n))
    m.cut('辐条分度孔',pattern(cyl(3,-1,h+2,(A+B)/2),n,180/n))
    m.cut('分度孔口倒角',pattern(Part.makeCone(2.9,4.1,1.2,V((A+B)/2,0,h-4.8)),n,180/n))
    for i in range(count):
        m.check(f'齿顶 {i+1}',pc(ra-.6,tau*i/count,h/2),True)
        m.check(f'齿间 {i+1}',pc(rp,tau*(i+.5)/count,h/2),False)
    m.check('轮辐',pc(A-2,.1,h/2),True)
    m.check('减重窗',pc(A+4,0,h/2),False)
    m.check('键槽',(0,r+2,H/2),False)


def yoke(m,p):
    a,b,h=p['length']/2,p['width']/2,p['base']
    c,t,z=p['ear_spacing']/2,p['ear_t'],p['axis_z']
    r=p['journal_d']/2
    m.cut('安装面外廓 R9',box(2*a+4,2*b+4,-1,h+2).cut(rr(2*a,2*b,9,-2,h+5)))
    m.cut('四角安装沉孔', [cyl(7.3,h-6,7,x,y) for x,y in yoke_bolts()])
    m.cut('底板中部避空窗',rr(26,54,10,-1,h+2))
    ears=[]
    for sign in (-1,1):
        x=sign*c-t/2
        # Tangency of a straight leg to the full-radius crown.
        root, crown=39,31
        depth=z-(h-1)
        angle=atan2(-depth,root)+acos(crown/hypot(root,depth))
        u,v=crown*cos(angle), z+crown*sin(angle)
        A,B,C,D=V(x,-root,h-1),V(x,root,h-1),V(x,u,v),V(x,-u,v)
        ear=prism([Part.makeLine(A,B),Part.makeLine(B,C),arc(C,V(x,0,z+crown),D),
                   Part.makeLine(D,A)],V(t,0,0))
        ear=ear.makeChamfer(1.2,[e for e in ear.Edges if e.BoundBox.ZMax>z+crown-.02
                                  and e.BoundBox.XLength<.01])
        ears.append(ear)
    m.fuse('相切圆弧双耳',ears)
    webs=[]
    for sign in (-1,1):
        for y in (-22,22):
            pts=[V(sign*u,y-3,w) for u,w in [(15,h-1),(c-t/2+2,h-1),
                                             (c-t/2+2,z-17),(c-t/2-2,z-17),(15,h+5)]]
            webs.append(path_prism(pts,V(0,6,0)))
    m.fuse('耳座四道加强肋',webs)
    m.cut('贯通镗孔',Part.makeCylinder(r,2*a,V(-a,0,z),X))
    def ends(radius,depth,yoff=0,zoff=0):
        return [Part.makeCylinder(radius,depth+1,V(sign*(c+t/2+1),yoff,z+zoff),V(-sign,0,0))
                for sign in (-1,1)]
    m.cut('轴承定位沉台',ends(r+5,4))
    m.cut('轴承座口倒角',[Part.makeCone(r+6.6,r+4.9,1.7,V(s*(c+t/2+.7),0,z),V(-s,0,0))
                          for s in (-1,1)])
    holes=[]
    for i in range(6):
        q=pi/6+tau*i/6
        holes.append(Part.makeCylinder(2.3,2*a,V(-a,25*cos(q),z+25*sin(q)),X))
    m.cut('端盖六孔同轴钻通',holes)
    m.cut('端盖螺钉沉孔',[o for i in range(6) for o in ends(3.65,3.1,
                            25*cos(pi/6+tau*i/6),25*sin(pi/6+tau*i/6))])
    m.cut('装配销孔',[cyl(3,-1,h+2,x,y) for x,y in [(60,-9),(-60,9)]])
    for s in (-1,1):
        m.check('轴心',(s*c,0,z),False)
        m.check('座孔壁',(s*c,r+2,z),True)
        m.check('沉台',(s*(c+t/2-1),r+2,z),False)
        m.check('冠部螺孔',(s*c,0,z+25),False)
        m.check('支撑筋',(s*27,22,h+3),True)
    m.check('底板中心',(0,0,2),False)
    m.check('安装座',(a-4,0,h/2),True)


def barrel(m,p):
    R,r,h,H=p['diameter']/2,p['bore']/2,p['base'],p['body_h']
    f=p['flange_d']/2
    m.cut('法兰外缘倒角',section_turn([(f-1,0),(f-2,-1),(f+2,-1),(f+2,h+1),
                                       (f-2,h+1),(f,h-1),(f,1)]))
    m.cut('法兰分度沉孔', pattern(cyl(4.4,h-4,5,54),8))
    m.fuse('鼓体与凸缘',section_turn([(r,h-1),(R,h-1),(R+1,h),(R,h+1),
                      (R,H-1.5),(R-1.5,H),(r,H)]))
    m.cut('背面定位止口',cyl(24,-1,4))
    m.cut('顶面环形沉槽',section_turn([(23,H+1),(42,H+1),(42,H),(41,H-1),
                            (41,H-4),(40,H-5),(24,H-5),(23,H-4)]))
    m.fuse('上轴颈',section_turn([(r,H-1),(21,H-1),(21,H+4),(20,H+5),(r,H+5)]))
    m.keyway(8,r,H+5,3.3)
    m.cut('顶面轴孔倒角', Part.makeCone(r-.2,r+1.5,1.7,V(0,0,H+3.8)))
    m.cut('底面定位孔倒角',Part.makeCone(25.5,23.8,1.7,V(0,0,-.5)))
    m.cut('端面工艺盲孔',pattern(cyl(4.25,H-13,10,32),8,22.5))
    m.cut('工艺孔口沉台',pattern(cyl(5.75,H-7,4,32),8,22.5))
    mid=(h+H)/2
    def track(a):
        return mid+p['lift']*.5*sin(p['cycles']*a+.25)
    # Periodic splines with a common angular parameter on both radii.
    # The radial surfaces interpolate between them without a break at zero.
    def guide(rad,dz):
        count=p['cycles']*40
        points = [pc(rad,tau*i/count,track(tau*i/count)+dz) for i in range(count)]
        curve=Part.BSplineCurve()
        curve.interpolate(Points=points,PeriodicFlag=True,Parameters=[i/count for i in range(count+1)])
        return curve.toShape()
    g=p['slot_h']/2
    rails=[guide(R+2,-g),guide(R+2,g),guide(R-p['slot_depth'],g),guide(R-p['slot_depth'],-g)]
    walls=[]
    # Keep separate quarter-wave faces for robust BRep volume integration.
    sectors=p['cycles']*4
    for j in range(sectors):
        spans=[e.Curve.toShape(j/sectors,(j+1)/sectors) for e in rails]
        walls.extend(Part.makeRuledSurface(spans[i],spans[(i+1)%4]) for i in range(4))
    shell=Part.makeShell(walls)
    assert shell.isClosed()
    swept=Part.makeSolid(shell)
    if swept.Volume<0: swept.reverse()
    assert swept.isValid() and swept.Volume>0
    m.cut('闭合正弦曲线槽 · 周期样条直纹面',swept,False)
    removed = m.top.Base.Shape.Volume-m.top.Shape.Volume
    theoretical = pi*(R*R-(R-p['slot_depth'])**2)*p['slot_h']
    assert abs(removed-theoretical)<.01, (removed,theoretical)
    m.extra['groove_volume_mm3'] = {'theoretical':theoretical,'measured':removed}
    for i in range(24):
        a=tau*i/24
        m.check('槽内',pc(R-1,a,track(a)),False)
        m.check('槽底',pc(R-p['slot_depth']-1,a,track(a)),True)
        m.check('槽肩',pc(R-1,a,track(a)+g+.4),True)
    m.check('轴孔',(0,0,h+3),False)
    m.check('法兰止口',(20,0,1),False)
    m.check('法兰实体',(20,0,h-1),True)


def rocker(m,p):
    pts=rocker_points()
    h=p['base']
    radii=[p['pivot_d']/2,p['small_d']/2,p['end_d']/2]
    heights=[p['pivot_h'],h+6,h+8]
    center=V(-9,-4,0)
    def shell(off,z,height):
        # Exact external common tangents between circular bearing pads.
        az=[]
        for i,(x,y,r) in enumerate(pts):
            u,v,s=pts[(i+1)%3]
            az.append(atan2(v-y,u-x)-acos((r-s)/hypot(u-x,v-y)))
        edges=[]
        for i,(x,y,r) in enumerate(pts):
            a,b=az[i-1],az[i]
            while b<a: b+=tau
            c=V(x,y,z)
            u,v,s=pts[(i+1)%3]
            edges.extend([arc(c+pc(r-off,a),c+pc(r-off,(a+b)/2),c+pc(r-off,b)),
                          Part.makeLine(c+pc(r-off,b),V(u,v,z)+pc(s-off,b))])
        return prism(edges,V(0,0,height))
    m.cut('三支点外公切线外廓',box(180,130,-1,h+2).cut(shell(0,-2,h+4)))
    def cavities(step,z,depth):
        rib=p['rib']
        cut=shell(rib+step,z,depth)
        cut=cut.cut(cyl(9+step,z-1,depth+2,center.x,center.y))
        for x,y,r in pts:
            cut=cut.cut(cyl(r+step,z-1,depth+2,x,y))
            a=V(x,y,z-1)
            b=V(center.x,center.y,z-1)
            side=(a-b).cross(Z)
            side.normalize()
            side=side*(rib/2+step)
            cut=cut.cut(path_prism([a-side,b-side,b+side,a+side],V(0,0,depth+2)))
        cut=cut.removeSplitter()
        print('cavities',len(cut.Solids),flush=True)
        assert len(cut.Solids)==3
        windows=[]
        for s in cut.Solids:
            edges=[e for e in s.Edges if e.BoundBox.ZLength>depth-.01]
            windows.append(s.makeFillet(3,edges))
        return windows
    m.cut('双面减重型腔 · 三向筋条',cavities(0,h-4,5)+cavities(0,-1,5))
    m.cut('圆角贯通三角窗',cavities(3,-1,h+2))
    for i,(x,y,r) in enumerate(pts):
        H=heights[i]
        bore=radii[i]
        boss=section_turn([(bore,h-1),(r-.9,h-1),(r-.9,h),(r-2,h+1.1),
                           (r-2,H-1),(r-3,H),(bore,H)])
        boss.translate(V(x,y,0))
        m.fuse(['主轴座','短臂衬套座','长臂衬套座'][i],boss)
        m.drill(f'支点 {i+1} · 轴肩台阶',bore+3,H-3,H+1,x,y)
        m.cut(f'支点 {i+1} · 轴孔下倒角',Part.makeCone(bore+1.5,bore-.2,1.7,V(x,y,-.5)))
        m.check('轴孔',(x,y,H-4),False)
        m.check('支承环',(x+bore+1,y,H-4),True)
        m.check('轴肩',(x+bore+1,y,H-2),False)
    m.drill('筋条交点工艺孔',4,-1,h+1,center.x,center.y)
    m.drill('工艺孔沉台',6,h-2,h+1,center.x,center.y)
    m.check('下窗',(0,-32,8),False)
    m.check('下缘',(0,-45,8),True)
    m.check('交点底环',(center.x+5,center.y,3),True)


def catalog(folder):
    doc=App.newDocument('AX5_Catalog')
    doc.Label='复杂零件 · 六件套'
    objects=[]
    for i,(key,p) in enumerate(DESIGNS.items()):
        model=Part.read(str(MODELS/key/(key+'.step')))
        bounds=model.optimalBoundingBox(False)
        x=(i%3-1)*197
        y=(.5-i//3)*182
        model.translate(V(x-bounds.Center.x,y-bounds.Center.y,-bounds.ZMin))
        item=doc.addObject('Part::Feature','Part_'+key)
        item.Label=f"{i+1:02d}  {p['title']}"
        item.Shape=model
        item.addProperty('App::PropertyString','Features','Design')
        item.Features=p['features']
        item.addProperty('App::PropertyString','EditableFile','Design')
        item.EditableFile=f'models/{key}/{key}.FCStd'
        objects.append(item)
    doc.recompute()
    doc.saveAs(str(folder/'catalog.FCStd'))
    group=Part.makeCompound([i.Shape for i in objects])
    group.exportStep(str(folder/'catalog.step'))
    App.closeDocument(doc.Name)
    test=App.openDocument(str(folder/'catalog.FCStd'))
    assert len(test.Objects)==6 and all(t.Shape.isValid() for t in test.Objects)
    rb=Part.read(str(folder/'catalog.step'))
    assert len(rb.Solids)==6 and rb.isValid() and all(t.isClosed() for t in rb.Solids)
    App.closeDocument(test.Name)
    for name in ('catalog.FCStd','catalog.step'):
        shutil.copy(folder/name,HERE/name)


if __name__=='__main__':
    main()

