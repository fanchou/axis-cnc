"""FreeCAD reference solids, independent of NC, stock samples and the renderer.
Distances in mm. Local zero is the centre of the uppermost pilot face.
Run with FreeCAD's Python. Each exported STEP is reloaded before tessellation.
"""
import FreeCAD as App
import Part
import MeshPart
import json
import sys
from math import atan2, cos, sin, radians, degrees, pi, exp, log
from pathlib import Path

V = App.Vector
Z = V(0, 0, 1)
ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / 'reports/axis525/cad'
MODELS = ROOT / 'cad/models'
SLUGS = {22:'spiral-shaft', 23:'barrel-cam', 24:'fluted-crown'}
ARC = 1.5*pi


def polar(r, degrees_, z):
    a = radians(degrees_)
    return V(r*cos(a), r*sin(a), z)


def cylinder(r, lower, upper, xy=V()):
    return Part.makeCylinder(r, upper-lower, xy+V(0, 0, lower))


def turned(steps):
    # Revolve an axial section; retain the full-diameter flange as a datum.
    points = [V()]
    z = 0
    for r, bottom in steps:
        points += [V(r, 0, z), V(r, 0, bottom)]
        z = bottom
    points += [V(0, 0, z), V()]
    return Part.Face(Part.makePolygon(points)).revolve(V(), Z, 360)


def swept_round(path, n, closed=False):
    # Interpolate the nine rational poles of the exact circular sections.
    # The longitudinal seam stays on the outer (non-contact) side of the tube.
    us = [k/n for k in range(n+1)]
    net = []
    for t in us[:-1] if closed else us:
        p = path(t)
        tangent = (path(t+1e-6) - path(t-1e-6)).normalize()
        if not net:
            first = -tangent
        if path == shaft:
            s = -6+(43+ARC)*t
        elif path == crown:
            s = -20+(39+ARC)*t
        else:
            s = ARC
        q = max(0.,min(ARC,s))/3
        up = polar(sin(q), degrees(atan2(p.y,p.x)), cos(q))
        w = up.cross(tangent).normalize()
        v = tangent.cross(w).normalize()
        net.append([p+a*6*v+b*6*w for a,b in ((1,0),(1,1),(0,1),(-1,1),(-1,0),(-1,-1),(0,-1),(1,-1),(1,0))])
    curves = []
    for poles in zip(*net):
        curve = Part.BSplineCurve()
        curve.interpolate(Points=list(poles), Parameters=us, PeriodicFlag=closed)
        curves.append(curve.getPoles())
    poles = list(zip(*curves))
    surface = Part.BSplineSurface()
    surface.buildFromPolesMultsKnots(poles,curve.getMultiplicities(), [3,2,2,2,3],
        curve.getKnots(), [0.,1.,2.,3.,4.],closed,False,3,2,[[1.,.5**.5]*4+[1.]]*len(poles))
    faces = [surface.toShape()]
    if not closed:
        for c,direction in [(path(0.),first),(path(1.),tangent)]:
            cap = Part.makeSphere(6., c, direction,0.,90.)
            faces += [f for f in cap.Faces if isinstance(f.Surface,Part.Sphere)]
    skin = Part.makeCompound(faces)
    skin.sewShape()
    print('shells',len(skin.Shells),skin.isValid())
    shell = skin.Shells[0] if skin.Shells else Part.makeShell(skin.Faces)
    tube = Part.makeSolid(shell)
    if tube.Volume < 0: tube.reverse()
    print('tube',tube.Volume,tube.isValid(),tube.isClosed())
    assert tube.isValid() and tube.isClosed()
    return tube


def shoulder(r, z, s):
    if s < 0:
        return r+s, z+3.
    if s > ARC:
        return r+3., z+ARC-s
    return r+3.*sin(s/3.), z+3.*cos(s/3.)


def shaft(t):
    r, z = shoulder(21, 0, -6+(43+ARC)*t)
    return polar(r, 90-450*t, z)


def wave(t):
    return polar(33.8, 90-360*t, -21+7*cos(4*pi*t))


def crown(t):
    d = -20+(39+ARC)*t
    r, z = shoulder(47, -9, d)
    # Increase the twist at the shoulder to preserve a continuous root.
    h = min(ARC, d)
    angle = 29+.48*(20+h)+2.3*log(1+exp((h+6)/2))
    if d > ARC:
        u = max(0., .8-(d-ARC)/10.)
        angle += degrees((1-u*u)**.5-.6)*10/47
    return polar(r, angle, z)


def channel(angle):
    # The curved blade passages terminate in semicircles of radius 9.
    b = radians(18)
    o = V(25-35*sin(b), 35*cos(b), 0)
    def p(a, r=35):
        return o + polar(r, a-90, 0)
    edges = [Part.Arc(p(18,44),p(60,44),p(102,44)).toShape(),
             Part.makeLine(p(102,44),p(102,26)),
             Part.Arc(p(102,26),p(60,26),p(18,26)).toShape(),
             Part.Arc(p(18,26),V(25,0,0)-polar(9,18,0),p(18,44)).toShape()]
    void = Part.Face(Part.Wire(edges)).extrude(V(0,0,-47))
    void.translate(V(0,0,1))
    void.rotate(V(), Z, angle)
    return void


def model(idx):
    if idx == 22:
        part = turned([(21,-46), (25,-54), (28,-62), (30,-70), (40,-80)])
        cbore = (8.5, 5)
        bolts = [(35,0,6)]
        groove = swept_round(shaft, 340)
        copies = [(0,0), (180,0)]
    elif idx == 23:
        part = turned([(18,-6),(30,-56),(32,-68),(40,-80)])
        cbore = (11, 4)
        bolts = [(36,0,6), (22,30,6)]
        groove = swept_round(wave, 160, closed=True)
        copies = [(0,0),(0,-19)]
    else:
        part = turned([(15,-9), (47,-46), (52,-54)])
        cbore = (10, 4)
        holes = []
        for k in range(6):
            part = part.cut(channel(60*k))
            p = V(25-35*sin(radians(18)),35*cos(radians(18)),0) + polar(35,-34,0)
            p = App.Rotation(Z,60*k).multVec(p)
            holes.append(cylinder(3,-55,1,p))
        part = part.cut(holes)
        bolts = []
        groove = swept_round(crown, 160)
        copies = [(60*k,0) for k in range(6)]
    print(idx, 'revolved body and channels',round(part.Volume,3), flush=True)
    part = part.cut(cylinder(6,-81,2)).cut(cylinder(cbore[0],-cbore[1],2))
    for r, offset, count in bolts:
        part = part.cut([cylinder(3,-81,1,polar(r,offset+360*k/count,0)) for k in range(count)])
    for angle, offset in copies:
        tool = groove.copy()
        tool.rotate(V(), Z, angle)
        tool.translate(V(0,0,offset))
        part = part.cut(tool)
        print(idx,angle,offset,'channel',round(part.Volume,3),part.isValid(), flush=True)
    return part.removeSplitter()


def build(idx):
    slug = SLUGS[idx]
    dest = MODELS / slug
    dest.mkdir(parents=True, exist_ok=True)
    OUT.mkdir(parents=True, exist_ok=True)
    doc = App.newDocument('Rotary' + str(idx))
    solid = model(idx)
    assert solid.isValid() and len(solid.Solids) == 1 and solid.Volume > 1
    item = doc.addObject('Part::Feature','Reference')
    item.Label = slug
    item.Shape = solid
    doc.recompute()
    doc.saveAs(str(OUT/(slug+'.FCStd')))
    path = OUT/(slug+'.step')
    solid.exportStep(str(path))
    cad = Part.read(str(path))
    print('STEP',cad.isValid(),len(cad.Solids),cad.Volume, solid.Volume)
    assert cad.isValid() and len(cad.Solids) == 1
    source_mesh = MeshPart.meshFromShape(Shape=solid, LinearDeflection=.007, AngularDeflection=.13, Relative=False)
    mesh = MeshPart.meshFromShape(Shape=cad, LinearDeflection=.007, AngularDeflection=.13, Relative=False)
    mesh.removeDuplicatedPoints()
    mesh.removeDuplicatedFacets()
    print(slug, 'facets',mesh.CountFacets,'closed',mesh.isSolid(), 'volume',cad.Volume,flush=True)
    print('volumes',source_mesh.Volume,mesh.Volume)
    assert abs(source_mesh.Volume-mesh.Volume)/mesh.Volume < 0.0001
    assert mesh.CountFacets <= 350000 and mesh.isSolid()
    mesh.write(str(dest/'target.stl'))
    (dest/'reference.json').write_text(json.dumps(dict(slug=slug,volume_mm3=cad.Volume,
        triangles=mesh.CountFacets,step_valid=True,solids=len(cad.Solids)), indent=2)+'\n')
    App.closeDocument(doc.Name)


if __name__ == '__main__':
    for idx in (map(int,sys.argv[1:]) if sys.argv[1:] else SLUGS):
        build(idx)
