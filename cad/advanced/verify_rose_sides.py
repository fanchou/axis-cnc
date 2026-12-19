"""Probe the trimmed STEP in every rose map tile with excess lateral removal.
FreeCAD Python. Keep the original axial verdicts and report missing data.
"""
import FreeCAD
import Part
import base64
import math
from report_axis58 import HERE, ROOT, APP, DEST, read, sha
from verify_workpieces import Replay, json_save


def columns(grid, setup, direction):
    # Reverse the row flip and conservative OR reduction in solid.rs.
    w = math.ceil(setup['depth' if direction == 'x' else 'width'] / setup['pitch'])
    h = math.ceil(setup['height'] / setup['pitch'])
    stride = (max(w, h) + 219) // 220
    m = grid['map']
    assert (m['width'], m['height']) == (math.ceil(w/stride), math.ceil(h/stride))
    for index, flags in enumerate(base64.b64decode(m['values'])):
        if not flags & 8:
            continue
        x0 = index % m['width'] * stride
        y0 = (m['height'] - 1 - index // m['width']) * stride
        for y in range(y0, min(y0 + stride, h)):
            for x in range(x0, min(x0 + stride, w)):
                yield index, (x+.5-w/2)*grid['step'][0], (y+.5-h)*grid['step'][1]


def run():
    v = read(DEST/'after/rose.json')
    step = HERE/'models/rose/rose.step'
    offsets = read(ROOT/'reports/precision/step/rose.json')
    dll = APP/'cnc_engine.dll'
    assert v['sha'] == sha(dll)
    assert v['cad_samples']['step'] == offsets['step'] == sha(step)
    V = FreeCAD.Vector
    offset = V(*offsets['offset'])
    shape = Part.read(str(step))
    faces = [(i+1, f, f.Surface, f.BoundBox) for i, f in enumerate(shape.Faces)]
    data = dict(engine=v['sha'], step=sha(step), code_hash=v['code_hash'], offset=offsets['offset'])
    sim = Replay(dll)
    try:
        job = sim(op='workpiece', key='rose')
        assert sha_code(job['code']) == v['code_hash']
        assert not sim(op='verify')['alarm']
        for direction in 'xy':
            grid = v['lateral'][direction]
            along_x = direction == 'x'
            d = V(1,0,0) if along_x else V(0,1,0)
            probes, rays = [], []
            for tile, u, z in columns(grid, v['setup'], direction):
                q = offset + (V(0,u,z) if along_x else V(u,0,z))
                line = Part.Line(q,q+d)
                first = len(probes)
                for idx, face, surface, box in faces:
                    if not box.ZMin-1e-6 <= q.z <= box.ZMax+1e-6:
                        continue
                    if along_x and not box.YMin-1e-6 <= q.y <= box.YMax+1e-6:
                        continue
                    if not along_x and not box.XMin-1e-6 <= q.x <= box.XMax+1e-6:
                        continue
                    points, overlaps = surface.intersect(line)
                    assert not overlaps
                    for p in points:
                        hit = V(p.X, p.Y, p.Z)
                        if not face.isInside(hit, 1e-6, True):
                            continue
                        uv = surface.parameter(hit)
                        normal = face.normalAt(*uv)
                        assert (hit-face.valueAt(*uv)).Length < 1e-5
                        probes.append(dict(face=idx, point=list(hit-offset), normal=list(normal)))
                rays.append(dict(tile=tile, u=u, z=z, first=first, count=len(probes)-first))
            print(direction, 'columns', len(rays), 'probes', len(probes), flush=True)
            values = []
            for start in range(0, len(probes), 4096):
                values.extend(sim(op='normal_probes', points=[p['point']+p['normal'] for p in probes[start:start+4096]]))
            assert len(values)==len(probes)
            for p, value in zip(probes, values):
                p['normal_mm'] = value
            measured = [v for v in values if v is not None]
            limits = v['setup']['tolerance']
            info = dict(tiles=len({r['tile'] for r in rays}), columns=len(rays),
                        no_intersection=sum(r['count']==0 for r in rays),
                        odd_intersections=sum(r['count']%2 for r in rays),
                        measured=len(measured), unresolved=len(values)-len(measured),
                        max_left_mm=max(0.,max(measured)), max_over_mm=max(0.,-min(measured)),
                        high=sum(q>limits['left_mm'] for q in measured),
                        deep=sum(q< -limits['over_mm'] for q in measured),
                        axial_deep=grid['deep'], axial_max_over_mm=grid['max_over'])
            print(direction, info, flush=True)
            data[direction] = dict(summary=info, rays=rays, probes=probes)
        json_save(DEST/'rose-sides.json', data)
    finally:
        sim.close()


def sha_code(code):
    from hashlib import sha256
    return sha256(code.encode()).hexdigest()


if __name__=='__main__':
    run()
