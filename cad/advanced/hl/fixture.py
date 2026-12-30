"""Parametric open slot for native integration tests. No production NC output."""
import json
from pathlib import Path
import struct
import tempfile

from .replay import Axis, project, isolated
from .candidates import require


def slot_stl(width, length, shoulder=False):
    w = width / 2
    ring = [(-w, -6), (w, -6), (w, 0), (4, 0), (4, -1), (-4, -1), (-4, 0), (-w, 0)]
    if shoulder:
        ring = [(-w, -6), (w, -6), (w, -1), (-4, -1), (-4, 0), (-w, 0)]
    points = [(x, y, z) for y in (-length / 2, length / 2) for x, z in ring]
    faces = [(1, 2, 3), (1, 3, 4), (0, 1, 4), (0, 4, 5), (0, 5, 6), (0, 6, 7)]
    if shoulder:
        faces = [(0, 1, 3), (1, 2, 3), (0, 3, 4), (0, 4, 5)]
    n = len(ring)
    triangles = faces + [(c + n, b + n, a + n) for a, b, c in faces]
    for a in range(n):
        b = (a + 1) % n
        triangles.extend([(a, a + n, b + n), (a, b + n, b)])
    return struct.pack('<80sI', b'slot', len(triangles)) + b''.join(
        struct.pack('<12fH', 0, 0, 0, *points[a], *points[b], *points[c], 0)
        for a, b, c in triangles)


def rough_slot(length):
    # Expose the two walls before evaluating their normals. Leave 0.6 mm
    # radial stock. The independent checks include this entire parent NC.
    y = length / 2 + 3
    return (f'G90 G21 G17 G94 G80\nG0 Z25\nT2 M6\nM3 S10500\nM8\n'
            f'G0 X-1.4 Y{-y}\nG1 Z-1 F180\nG1 Y{y}\nG1 X1.4\nG1 Y{-y}\n'
            'G0 Z25\nG0 X0 Y0\nM9\nM5\nM30\n')


def fixture(lib, width=20, length=12, shoulder=False, *, rough=False):
    setup = dict(width=width, depth=length, height=6, round=False, bonded=True,
                 jaw=0, pitch=.125, rapid=9000, accel=650, material='aluminum',
                 kc=750, density=2.7, precise_arcs=True,
                 tools=[dict(id=i, diameter=d, ball=i == 1, holder=16,
                             flute=8, length=20, teeth=2) for i, d in [(1, 2), (2, 4)]])
    with tempfile.TemporaryDirectory() as tmp, Axis(lib) as axis:
        path = Path(tmp) / 'slot.stl'
        path.write_bytes(slot_stl(width, length, shoulder))
        job = axis('reference', path=str(path), setup=setup, code=rough_slot(length) if rough else 'G0 Z26\nG0 Z25\nM30\n')
        source = project(axis, job)
    half = length / 2 + 3
    rest = dict(op='rest_auto', tool=1, mode='fixed', angle=0, c=0,
                step=.25, depth=.5, feed=380, rpm=8200, directions=[0])
    rows = [-1.99, 1.9, 5.8] if shoulder else [-1.99, 0, 1.99]
    route = dict(op='route_plan', tool=2, mode='fixed', feed=180, split=1, min_mm3=.002,
                 paths=[[[x, y, -.99, 0, 0] for y in (-half, half)] for x in rows])
    return source, [rest, route]


def smoke(lib):
    source, recipes = fixture(lib)
    initial = isolated(lib, 'inspect', 90, source=source)['data']['report']
    for recipe in recipes:
        result = isolated(lib, 'plan', 90, source=source, recipe=recipe)['data']
        require('code' in result, repr(result))
        replay = isolated(lib, 'inspect', 90, source=dict(source, code=result['code']),
                          start=result['start'])['data']
        report = replay['report']
        gain = [base['solid']['residual_mm3'] - new['solid']['residual_mm3']
                for base, new in ((initial, report), (initial['refine'], report['refine']))]
        print('HL-SMOKE', recipe['op'], json.dumps(dict(
            gain=gain, scope=replay['scope'], guard=replay['guard'], qualified=report['qualified'],
            normal=report['normal']['unresolved'], alarm=report['alarm'])), flush=True)
        require(min(gain) > 0 and replay['scope']['tools'] == [recipe['tool']]
                and replay['scope']['fixed'] and report['alarm'] is None
                and report['refine']['alarm'] is None, 'no controlled removal')
        if recipe['op'] == 'route_plan':
            require(replay['guard']['passed'], 'sweep guard')


if __name__ == '__main__':
    import sys
    smoke(sys.argv[1])
