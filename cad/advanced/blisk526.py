"""Independent analytic CAD for a swept twelve-vane axial rotor.

A passage is bounded by two offset ruled surfaces. Its R6 root connects
them along a helical spine. Dimensions are in mm, angles in radians.
The STEP and its re-imported mesh do not depend on NC or stock samples.
Run using FreeCAD's Python.
"""
import FreeCAD as App
import Part
import MeshPart
from math import cos, sin, radians, atan2, tau
from pathlib import Path
import json

V = App.Vector
Z = V(0, 0, 1)
ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / 'reports/axis526/cad'
MODEL = ROOT / 'cad/models/twist-blisk'


def tensor(rows):
    """Tensor product interpolation with identical parameterization on seams."""
    def interpolate(seq):
        c = Part.BSplineCurve()
        c.interpolate(Points=list(seq), Parameters=[i/(len(seq)-1) for i in range(len(seq))])
        return c
    u = [interpolate(col) for col in zip(*rows)]
    v = [interpolate(row) for row in zip(*(c.getPoles() for c in u))]
    surface = Part.BSplineSurface()
    surface.buildFromPolesMultsKnots([c.getPoles() for c in v],
        u[0].getMultiplicities(), v[0].getMultiplicities(),
        u[0].getKnots(), v[0].getKnots(), False, False, 3, 3)
    return surface


def profile(d):
    phi = .023*(d-8)
    p = V(34*cos(phi),34*sin(phi),-d)
    dp = V(-.782*sin(phi), .782*cos(phi), -1)
    b = radians(22*(52-d)/56)
    db = -radians(22/56)
    a = phi + radians(-5+35*(d+4)/56)
    da = .023 + radians(35/56)
    def flank(sign):
        q = a - sign*radians(6.7)
        u = V(cos(q)*cos(b),sin(q)*cos(b),sin(b))
        du = V(-sin(q)*cos(b)*da-cos(q)*sin(b)*db,
                cos(q)*cos(b)*da-sin(q)*sin(b)*db,cos(b)*db)
        def offset(s):
            n = (dp+s*du).cross(u).normalize()
            return p+s*u+6*sign*n
        return [offset(2*k) for k in range(22)]
    left,right = flank(1),flank(-1)
    x = (left[0]-p).normalize()
    y = dp.cross(x).normalize()
    v = (right[0]-p).normalize()
    sweep = atan2(v.dot(y),v.dot(x)) % tau
    assert 2.7 < sweep < 3.15
    root = [p+6*(cos(sweep*k/28)*x+sin(sweep*k/28)*y) for k in range(29)]
    return left,right,root


def passage():
    left,right,root = [tensor(rows) for rows in zip(*(profile(-4+i*.5) for i in range(113)))]
    faces = [f.toShape() for f in (left, right, root)]
    faces.append(Part.makeRuledSurface(left.vIso(1.).toShape(),right.vIso(1.).toShape()))
    for t in (0.,1.):
        faces.append(Part.makeRuledSurface(left.uIso(t).toShape(),right.uIso(t).toShape()))
        arc = root.uIso(t).toShape()
        faces.append(Part.Face(Part.Wire([arc,Part.makeLine(right.value(t,0.),left.value(t,0.))])))
    shell = Part.makeCompound(faces)
    shell.sewShape()
    assert len(shell.Shells)==1 and shell.Shells[0].isClosed()
    tool = Part.makeSolid(shell.Shells[0])
    if tool.Volume < 0: tool.reverse()
    assert tool.isValid() and tool.Volume > 0
    return tool


def blank():
    # Turned section including both bearing seats, bore and upper register.
    section = [(9.5,0),(21,0),(21,-9),(60,-9),(60,-40),(24,-40),
               (24,-52),(21,-52),(21,-66),(6,-66),(6,-5),(9.5,-5),(9.5,0)]
    obj = Part.Face(Part.makePolygon([V(r,0,z) for r,z in section])).revolve(V(),Z,360)
    for i in range(8):
        a = i*tau/8
        p = V(16*cos(a),16*sin(a),0)
        obj = obj.cut(Part.makeCylinder(3,68,p-Z*67))
        obj = obj.cut(Part.makeCylinder(3.8,4,p-Z*3))
    return obj


def build():
    OUT.mkdir(parents=True,exist_ok=True)
    MODEL.mkdir(parents=True,exist_ok=True)
    obj = blank()
    groove = passage()
    print('passage',groove.Volume,groove.isValid(),flush=True)
    family = []
    for i in range(12):
        slot = groove.copy()
        slot.rotate(V(),Z,30*i)
        family.append(slot)
    obj = obj.cut(family)
    print('rotor',len(obj.Solids),obj.isValid(),obj.Volume,len(obj.Faces),flush=True)
    assert obj.isValid() and len(obj.Solids)==1
    doc = App.newDocument('Rotor526')
    item = doc.addObject('Part::Feature','Blisk')
    item.Label = '十二叶整体涡轮盘'
    item.Shape = obj
    doc.recompute()
    doc.saveAs(str(OUT/'twist-blisk.FCStd'))
    path = OUT/'twist-blisk.step'
    obj.exportStep(str(path))
    cad = Part.read(str(path))
    print('STEP',cad.isValid(),len(cad.Solids),cad.Volume,flush=True)
    assert cad.isValid() and len(cad.Solids)==1
    def mesh(shape):
        m=MeshPart.meshFromShape(Shape=shape,LinearDeflection=.008,AngularDeflection=.14,Relative=False)
        m.removeDuplicatedPoints()
        m.removeDuplicatedFacets()
        return m
    source, checked = mesh(obj), mesh(cad)
    print('mesh',source.Volume,checked.Volume,checked.CountFacets,checked.isSolid(),flush=True)
    assert abs(source.Volume/checked.Volume-1.) < .0001
    assert checked.CountFacets <= 350000 and checked.isSolid()
    checked.write(str(MODEL/'target.stl'))
    (MODEL/'reference.json').write_text(json.dumps(dict(slug='twist-blisk',
        volume_mm3=checked.Volume,triangles=checked.CountFacets,step_valid=True,
        solids=1,passages=12,bolt_circle_mm=32),indent=2)+'\n')
    App.closeDocument(doc.Name)


if __name__ == '__main__':
    build()
