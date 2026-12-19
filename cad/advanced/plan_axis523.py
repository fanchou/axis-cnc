"""Generate and verify AXIS 5.23.0 process plans under cad/advanced/process523/.

Each plan is stored as a compact FinishingPlan JSON (source FNV-1a signature,
UTF-8 byte-offset edits, updated tool table, and optional updated drive block)
so native/src/workpieces.rs applies it deterministically on top of 5.22.0.
"""
import FreeCAD
import Part
import difflib
import json
import math
import sys
import time
from pathlib import Path
import numpy as np

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

from verify_axis521 import Replay, read, ROOT, json_save
from blade_cam import blade_faces, MODELS
from finish516 import groove_envelope, start, finish
from flank_envelope import constraints
from hub522 import rotate
from solid_cam import mesh

OUT_DIR = ROOT / 'cad/advanced/process523'
DLL = str(ROOT / 'native/target/release/cnc_engine.dll')


def fnv1a_64(text: str) -> int:
    h = 0xCBF29CE484222325
    for b in text.encode('utf-8'):
        h = ((h ^ b) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return h


def compute_edits(old_code: str, new_code: str):
    """Return minimal UTF-8 byte-range (start, end, replacement) edits."""
    old_lines = old_code.splitlines(keepends=True)
    new_lines = new_code.splitlines(keepends=True)
    # Fast byte offset table for old_lines
    offsets = [0]
    acc = 0
    for ln in old_lines:
        acc += len(ln.encode('utf-8'))
        offsets.append(acc)
    sm = difflib.SequenceMatcher(None, old_lines, new_lines, autojunk=False)
    edits = []
    for tag, i1, i2, j1, j2 in sm.get_opcodes():
        if tag == 'equal':
            continue
        edits.append([offsets[i1], offsets[i2], ''.join(new_lines[j1:j2])])
    return edits


def apply_edits_py(old_code: str, edits):
    raw = old_code.encode('utf-8')
    out = bytearray()
    cur = 0
    for s, e, ins in edits:
        out.extend(raw[cur:s])
        out.extend(ins.encode('utf-8'))
        cur = e
    out.extend(raw[cur:])
    return out.decode('utf-8')


def save_plan(key: str, base_code: str, setup: dict, new_code: str, base_drive: dict):
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    edits = compute_edits(base_code, new_code)
    assert apply_edits_py(base_code, edits) == new_code, f'{key} roundtrip mismatch'
    plan = {
        'source': fnv1a_64(base_code),
        'edits': edits,
        'tools': setup['tools'],
    }
    if setup['drive'] != base_drive:
        plan['drive'] = setup['drive']
    path = OUT_DIR / f'{key}.json'
    path.write_text(json.dumps(plan, ensure_ascii=False, separators=(',', ':')), encoding='utf-8')
    mb = path.stat().st_size / (1024 * 1024)
    print(f'  saved {path.relative_to(ROOT)} ({mb:.2f} MB, {len(edits)} edits)', flush=True)


def check_step_probes(a: Replay, key: str, tol: dict):
    probes = read(ROOT / 'reports/precision/step' / f'{key}.json')['rows']
    raw = a(op='normal_probes', points=[r[1:] for r in probes])
    known = [x for x in raw if x is not None]
    hi = sum(1 for x in known if x > tol['left_mm'])
    deep = sum(1 for x in known if x < -tol['over_mm'])
    unk = len(raw) - len(known)
    return dict(points=len(raw), high=hi, deep=deep, unresolved=unk,
                max_left=max(known + [0.0]), max_over=-min(known + [0.0]))


def finalize_and_report(a: Replay, key: str, base_code: str, base_drive: dict, j: dict,
                        air_feed: float = 5000.0, run_feed_plan: bool = True,
                        full_inspect: bool = True):
    stl = str(MODELS / key / f'{key}.stl')
    a(op='reference', path=stl, setup=j['setup'], code=j['code'])
    v = a(op='verify')
    assert v['alarm'] is None, f'{key} alarm before feed_plan: {v["alarm"]}'
    if run_feed_plan and v['process']['flex_um'] > 48.0:
        fp = a(op='feed_plan', limit_um=48.0)
        j['code'] = fp['code']
        a(op='reference', path=stl, setup=j['setup'], code=j['code'])
        v = a(op='verify')
        assert v['alarm'] is None, f'{key} alarm after feed_plan: {v["alarm"]}'
    opt = a(op='optimize_air', air_feed=air_feed, pad_lines=0, drop_empty=False, fine_check=False)
    assert abs(opt['coarse_delta_mm3']) < 1e-9, f'{key} air delta={opt["coarse_delta_mm3"]}'
    j['code'] = opt['code']
    a(op='reference', path=stl, setup=j['setup'], code=j['code'])
    step = check_step_probes(a, key, j['setup']['tolerance'])
    save_plan(key, base_code, j['setup'], j['code'], base_drive)
    if full_inspect:
        ins = a(op='inspect_all')
        print(
            f'[{key} 5.23 DONE] qualified={ins["qualified"]} '
            f'res={ins["solid"]["residual_mm3"]:.2f} miss={ins["solid"]["missing_mm3"]:.6f} '
            f'Z_out={ins["surface_band"]["outside"]} Fine_out={ins["refine"]["surface_band"]["outside"]} '
            f'LatX_out={ins["lateral"]["x"]["surface_band"]["outside"]} LatY_out={ins["lateral"]["y"]["surface_band"]["outside"]} '
            f'Adap_out={ins["adaptive"]["outside"]} Normal={ins["normal"]["high"]}/{ins["normal"]["unresolved"]} '
            f'STEP={step["high"]}/{step["deep"]}/{step["unresolved"]} (max={step["max_left"]:.4f}) '
            f'flex={ins["process"]["flex_um"]:.2f}um (T{ins["process"]["flex_tool"]}) '
            f'time={opt["old_seconds"]/60:.1f}m->{opt["new_seconds"]/60:.1f}m',
            flush=True,
        )
    else:
        v = a(op='verify')
        print(
            f'[{key} 5.23 VERIFY] alarm={v["alarm"]} '
            f'res={v["solid"]["residual_mm3"]:.2f} enc={v["solid"]["access"]["enclosed_mm3"]:.2f} '
            f'miss={v["solid"]["missing_mm3"]:.6f} Normal={v["normal"]["high"]}/{v["normal"]["unresolved"]} '
            f'STEP={step["high"]}/{step["deep"]}/{step["unresolved"]} (max={step["max_left"]:.4f}) '
            f'flex={v["process"]["flex_um"]:.2f}um (T{v["process"]["flex_tool"]}) '
            f'time={opt["old_seconds"]/60:.1f}m->{opt["new_seconds"]/60:.1f}m',
            flush=True,
        )


def plan_air_only(a: Replay, key: str):
    j = a(op='workpiece', key=key, optimized=True)
    base_code = j['code']
    base_drive = json.loads(json.dumps(j['setup']['drive']))
    finalize_and_report(a, key, base_code, base_drive, j, run_feed_plan=True, full_inspect=True)


def plan_gear(a: Replay):
    j = a(op='workpiece', key='gear', optimized=True)
    base_code = j['code']
    base_drive = json.loads(json.dumps(j['setup']['drive']))
    j['setup']['drive']['pockets'] = 16
    for t in j['setup']['tools']:
        if t['id'] in (3, 4):
            t['shank'] = 8.0
        elif t['id'] == 7:
            t['flute'] = 26.5
            t['length'] = 29.0
            t['shank'] = 8.0
        elif t['id'] == 8:
            t['shank'] = 6.0
    depth = j['setup']['height'] * 0.5 + 0.08
    t9 = dict(j['setup']['tools'][7], id=9, diameter=0.5, flute=round(depth + 0.62, 4),
              length=math.ceil(depth) + 4.0, holder=18.0, shank=6.0, taper=0.0, ball=False)
    j['setup']['tools'].append(t9)
    off = -read(ROOT / 'reports/precision/step/gear.json')['offset'][0]
    w, reach, d, clearance = 8.0, 15.3, 0.5, 0.001
    edge = w / 2 - d / 2 - clearance
    top = reach - d / 2 - clearance
    dist = 0.45

    def kw(reverse):
        sy = -1 if reverse else 1
        nc = start('KEYWAY MICRO T9 ' + ('B' if reverse else 'A'), 9, 14000)
        for sign in (-1, 1):
            x = off + edge * sign
            nc += [f'G0 X{x:.6f} Y{sy * (top - dist):.6f} Z5', 'G1 Z0.1 F120']
            for z in np.linspace(0.0, depth, math.ceil(depth / 0.35) + 1)[1:]:
                nc += [f'G1 Z{-z:.6f} F35', f'G1 Y{sy * top:.6f} F70',
                       f'G1 X{x - sign * dist:.6f}', f'G1 Y{sy * (top - dist):.6f}',
                       f'G1 X{x:.6f}']
            nc += ['G0 Z8']
        finish(nc)
        return '\n'.join(nc)

    j['code'] = j['code'].replace('AXIS_FLIP_X', kw(True) + '\nAXIS_FLIP_X')
    j['code'] = j['code'][:-4] + kw(False) + '\nM30\n'
    finalize_and_report(a, 'gear', base_code, base_drive, j, run_feed_plan=True, full_inspect=True)


def plan_barrel(a: Replay):
    j = a(op='workpiece', key='barrel', optimized=True)
    base_code = j['code']
    base_drive = json.loads(json.dumps(j['setup']['drive']))
    j['setup']['drive']['pockets'] = 16
    for t in j['setup']['tools']:
        if t['id'] == 4:
            t['shank'] = 14.0
        elif t['id'] in (5, 8):
            t['shank'] = 10.0
    depth = j['setup']['height'] * 0.5 + 0.08
    off = -read(ROOT / 'reports/precision/step/barrel.json')['offset'][0]
    w, reach = 8.0, 16.3
    for tid, d, dist, dz in [(9, 1.2, 0.95, 0.6), (10, 0.5, 0.40, 0.4)]:
        t = dict(j['setup']['tools'][1], id=tid, diameter=d, flute=round(depth + 0.62, 4),
                 length=math.ceil(depth) + 3.0, holder=18.0, shank=6.0, taper=0.0,
                 ball=False, profile='standard', angle=0.0, tip=0.0, corner=0.0, teeth=2)
        j['setup']['tools'].append(t)
        clearance = 0.002
        edge = w / 2 - d / 2 - clearance
        top = reach - d / 2 - clearance

        def kw(reverse, tid=tid, edge=edge, top=top, dist=dist, dz=dz):
            sy = -1 if reverse else 1
            nc = start(f'KEYWAY T{tid} ' + ('B' if reverse else 'A'), tid, 12000)
            for sign in (-1, 1):
                x = off + edge * sign
                nc += [f'G0 X{x:.6f} Y{sy * (top - dist):.6f} Z5', 'G1 Z0.1 F120']
                for z in np.linspace(0.0, depth, math.ceil(depth / dz) + 1)[1:]:
                    nc += [f'G1 Z{-z:.6f} F40', f'G1 Y{sy * top:.6f} F80',
                           f'G1 X{x - sign * dist:.6f}', f'G1 Y{sy * (top - dist):.6f}',
                           f'G1 X{x:.6f}']
                nc += ['G0 Z8']
            finish(nc)
            return '\n'.join(nc)

        j['code'] = j['code'].replace('AXIS_FLIP_X', kw(True) + '\nAXIS_FLIP_X')
        j['code'] = j['code'][:-4] + kw(False) + '\nM30\n'

    def chamfer_pass(name, specs):
        nc = start(name, 5, 8000)
        for outer, r_top, base, height in specs:
            clr = 0.003 if outer else 0.006
            r0 = (r_top + 2.5 + clr) if outer else (r_top - 2.5 - clr)
            r_app = r0 + (1.15 if outer else -1.15)
            nc += [f'G0 X{off + r_app:.6f} Y0', f'G1 Z{-base:.6f} F180']
            count = math.ceil(math.pi / math.acos(1 - 0.0012 / (abs(r0) + 2)))
            steps = max(40, math.ceil(height / 0.015))
            for d in np.linspace(0.0, height, steps)[1:]:
                r = (r_top + d + 2.5 + clr) if outer else (r_top - d - 2.5 - clr)
                nc += [f'G1 X{off + r:.6f} Z{-base - d:.6f} F140']
                for i in range(1, count + 1):
                    ang = math.tau * i / count
                    nc.append(
                        f'G1 X{off + r * math.cos(ang):.6f} Y{r * math.sin(ang):.6f}'
                        + (' F420' if i == 1 else '')
                    )
            nc += ['G0 Z8']
        finish(nc)
        return '\n'.join(nc)

    ch_b = chamfer_pass('FINE CHAMFER B', [(True, 59.0, 0.0, 1.0), (False, 25.0, 0.0, 1.0)])
    j['code'] = j['code'].replace('AXIS_FLIP_X', ch_b + '\nAXIS_FLIP_X')
    ch_a = chamfer_pass('FINE CHAMFER A', [
        (True, 20.0, 0.0, 1.0),
        (False, 14.0, 0.0, 1.0),
        (True, 46.5, 5.0, 1.5),
        (False, 42.0, 5.0, 1.0),
        (True, 23.0, 9.0, 1.0),
        (False, 41.0, 9.0, 1.0),
        (True, 48.0, 63.0, 1.0),
        (True, 59.0, 64.0, 1.0),
    ])
    j['code'] = j['code'][:-4] + ch_a + '\nM30\n'

    t11 = dict(j['setup']['tools'][3], id=11, diameter=1.2, flute=10.0, length=110.0,
               holder=22.0, shank=14.0, taper=0.0, ball=False, profile='standard',
               angle=0.0, tip=0.0, corner=0.0, teeth=2)
    j['setup']['tools'].append(t11)
    res = 720
    theta = np.linspace(0.0, math.tau, res + 1)
    tri = mesh(MODELS / 'barrel/barrel.stl')[0]
    tri[:, :, 0] -= off
    rhos = np.linspace(41.003, 47.98, 18)
    meshlo, meshhi = constraints(tri, theta, rhos, 0.6)
    margin = 0.003
    nc = start('T11 FINE CAM SIDEWALL FINISH', 11, 12000)
    nc += ['G0 X0 Y0 Z8', 'G0 C90', 'G0 X62', 'G0 A90']
    mid = -34.5 + 12 * math.sin(0.25)
    nc += [f'G0 Z{mid:.6f}', 'G0 X51']
    turns = 0
    for side in (0, 1):
        for k, rho in enumerate(rhos):
            lower, upper = groove_envelope(rho, theta, 0.6, margin)
            lower = np.maximum(lower, meshlo[k] + margin)
            upper = np.minimum(upper, meshhi[k] - margin)
            height = (lower, upper)[side]
            if k == 0:
                nc += [f'G1 X{rho + off:.6f} F150']
            nc += [f'G1 X{rho + off:.6f} Z{height[0]:.6f} F200']
            for i in range(1, res + 1):
                ang = theta[i]
                x = rho * math.cos(ang) + off
                c = 90 - 360 * turns - i * 360 / res
                nc.append(
                    f'G1 X{x:.6f} Y{rho * math.sin(ang):.6f} Z{height[i]:.6f} C{c:.6f}'
                    + (' F450' if i == 1 else '')
                )
            turns += 1
        nc += [f'G1 Z{mid:.6f} F200']
    nc += ['G1 X62 F220', 'G0 Y0 Z8', 'G0 A0', 'G0 X0', 'G0 C0']
    finish(nc)
    j['code'] = j['code'][:-4] + '\n'.join(nc) + '\nM30\n'
    finalize_and_report(a, 'barrel', base_code, base_drive, j, run_feed_plan=True, full_inspect=True)


def run_route_stages(a: Replay, j: dict, geom: dict, stages):
    base_blk = a(op='rest_blank', fine=False)['blank']
    fine_blk = a(op='rest_blank', fine=True)['blank']
    appended = []
    for name, tid, paths, feed, min_mm3 in stages:
        t0 = time.monotonic()
        geom_s = dict(geom, blank=base_blk)
        a(op='load', setup=j['setup'], code='G0 Z26\nG0 Z25\nM30\n', geometry=geom_s)
        rp = a(op='route_plan', fine_blank=fine_blk,
               options=[dict(tool=tid, paths=paths)], feed=feed, min_mm3=min_mm3)
        opt0 = rp['options'][0]
        print(
            f'  [{name} ({time.monotonic()-t0:.1f}s)] removed={opt0["removed"]} '
            f'tally={opt0["tally"]} flex={opt0["flex_um"]} sec={opt0["seconds"]/60:.1f}m reject={opt0["reject"]}',
            flush=True,
        )
        if rp['code']:
            cp = rp['code']
            appended.append(cp.rstrip()[:-3])
            a(op='load', setup=j['setup'], code=cp, geometry=geom_s)
            base_blk = a(op='rest_blank', fine=False)['blank']
            fine_setup = json.loads(json.dumps(j['setup']))
            fine_setup['pitch'] = 0.125
            a(op='load', setup=fine_setup, code=cp, geometry={'blank': fine_blk})
            fine_blk = a(op='rest_blank', fine=False)['blank']
    for seg in appended:
        j['code'] = j['code'][:-4] + seg + 'M30\n'


def plan_yoke(a: Replay):
    j = a(op='workpiece', key='yoke', optimized=True)
    base_code = j['code']
    base_drive = json.loads(json.dumps(j['setup']['drive']))
    j['setup']['drive']['pockets'] = 16
    # Safe stepped shanks on deep vertical tools (above the 67 mm ear zone); leave T6 untouched
    for t in j['setup']['tools']:
        if t['id'] in (3, 4):
            t['shank'] = 12.0
        elif t['id'] == 7:
            t['shank'] = 10.0
    t9 = dict(j['setup']['tools'][7], id=9, diameter=1.0, flute=68.0, length=82.0,
              holder=22.0, shank=10.0, taper=1.8, ball=True)
    t10 = dict(j['setup']['tools'][7], id=10, diameter=0.4, flute=68.0, length=82.0,
               holder=22.0, shank=10.0, taper=1.8, ball=True)
    t11 = dict(j['setup']['tools'][7], id=11, diameter=1.0, flute=28.0, length=34.0,
               holder=14.0, shank=6.0, taper=1.8, ball=True)
    j['setup']['tools'].extend([t9, t10, t11])

    off = read(ROOT / 'reports/precision/step/yoke.json')['offset']
    shape = Part.read(str(MODELS / 'yoke/yoke.step'))

    def face_curves(fi, nu, nv, swap=False, z_lo=-999, z_hi=999):
        f = shape.Faces[fi]
        u0, u1, v0, v1 = f.ParameterRange
        us = np.linspace(u0, u1, nu)
        vs = np.linspace(v0, v1, nv)
        out = []
        if not swap:
            for u in us:
                pts = []
                for v in vs:
                    if not f.isPartOfDomain(u, v):
                        continue
                    p = f.valueAt(u, v)
                    zw = p.z - off[2]
                    if zw < z_lo or zw > z_hi:
                        continue
                    n = f.normalAt(u, v)
                    if shape.isInside(p + n * 0.02, 0.001, False):
                        n = n * -1
                    pts.append([p.x - off[0], p.y - off[1], zw, n.x, n.y, n.z])
                if len(pts) >= 2:
                    out.append(pts)
        else:
            for v in vs:
                pts = []
                for u in us:
                    if not f.isPartOfDomain(u, v):
                        continue
                    p = f.valueAt(u, v)
                    zw = p.z - off[2]
                    if zw < z_lo or zw > z_hi:
                        continue
                    n = f.normalAt(u, v)
                    if shape.isInside(p + n * 0.02, 0.001, False):
                        n = n * -1
                    pts.append([p.x - off[0], p.y - off[1], zw, n.x, n.y, n.z])
                if len(pts) >= 2:
                    out.append(pts)
        return out

    # T11 (short Ø1.0 taper=1.8°): all 4 crown bevel cones + upper slanted bevels
    c11 = []
    for fi in (57, 89, 68, 80):
        c11.extend(face_curves(fi, 72, 11, swap=True))
    for fi in (11, 21, 14, 18, 37, 41):
        c11.extend(face_curves(fi, 44, 7, swap=True, z_lo=-31.0))

    # T9 (long Ø1.0 taper=1.8°): lower slanted bevels + rib walls & ear inner walls
    c9 = []
    for fi in (11, 21, 14, 18, 37, 41):
        c9.extend(face_curves(fi, 44, 7, swap=True, z_hi=-28.0))
    for sx in (-1, 1):
        for sy in (-1, 1):
            for y_wall, ny in [(sy * 19.0, -sy), (sy * 25.0, sy)]:
                for z in np.linspace(-66.4, -48.5, 22):
                    x_min = 15.0 if z <= -62.0 else 15.0 + 16.0 * (z + 62.0) / 14.0
                    xs = np.linspace(x_min + 0.55, 32.45, 24)
                    c9.append([[sx * x, y_wall, z, 0.0, ny, 0.0] for x in xs])
            for y_lo, y_hi, ny_pts in [(sy * 14.0, sy * 18.45, 10), (sy * 25.55, sy * 37.5, 16)]:
                ys = np.linspace(y_lo, y_hi, ny_pts)
                for z in np.linspace(-66.4, -48.5, 16):
                    c9.append([[sx * 33.0, y, z, -sx, 0.0, 0.0] for y in ys])

    # T10 (long Ø0.4 taper=1.8°): 45° bisector + tight wall strips into rib-to-ear & base corners
    c10 = []
    s2 = 1.0 / math.sqrt(2.0)
    shift = (0.20 + 0.005) * (1.0 - s2)
    for sx in (-1, 1):
        for sy in (-1, 1):
            for y_wall, ny in [(sy * 19.0, -sy), (sy * 25.0, sy)]:
                zs = np.linspace(-66.79, -48.02, 54)
                c10.append([[sx * (33.0 - shift), y_wall + ny * shift, z, -sx * s2, ny * s2, 0.0] for z in zs])
                for dx in (0.208, 0.34, 0.54, 0.82):
                    c10.append([[sx * (33.0 - dx), y_wall, z, 0.0, ny, 0.0] for z in zs])
                for dy in (0.208, 0.34, 0.54, 0.82):
                    c10.append([[sx * 33.0, y_wall + ny * dy, z, -sx, 0.0, 0.0] for z in zs])
                xs = np.linspace(15.0, 32.79, 40)
                c10.append([[sx * x, y_wall + ny * shift, -66.99263 + shift, 0.0, ny * s2, s2] for x in xs])
                for dy in (0.208, 0.42, 0.72):
                    c10.append([[sx * x, y_wall + ny * dy, -66.99263, 0.0, 0.0, 1.0] for x in xs])
            for y_lo, y_hi, npt in [(sy * 14.0, sy * 18.79, 18), (sy * 25.21, sy * 37.5, 26)]:
                ys = np.linspace(y_lo, y_hi, npt)
                c10.append([[sx * (33.0 - shift), y, -66.99263 + shift, -sx * s2, 0.0, s2] for y in ys])
                for dx in (0.208, 0.42, 0.72):
                    c10.append([[sx * (33.0 - dx), y, -66.99263, 0.0, 0.0, 1.0] for y in ys])

    stl = str(MODELS / 'yoke/yoke.stl')
    a(op='reference', path=stl, setup=j['setup'], code=j['code'])
    geom = a(op='geometry')

    s11 = a(op='solve_axis', tool=11, gap=0.002, allowance=0.010, max_tilt=80.0, a_step=5.0, curves=c11)
    s9 = a(op='solve_axis', tool=9, gap=0.002, allowance=0.006, max_tilt=78.0, a_step=6.0, curves=c9)
    s10 = a(op='solve_axis', tool=10, gap=0.002, allowance=0.005, max_tilt=78.0, a_step=6.0, curves=c10)
    print(f'  [yoke solve] T11={s11["covered"]}/{s11["covered"]+s11["blocked"]} '
          f'T9={s9["covered"]}/{s9["covered"]+s9["blocked"]} '
          f'T10={s10["covered"]}/{s10["covered"]+s10["blocked"]}', flush=True)

    run_route_stages(a, j, geom, [
        ('T11_BEVEL', 11, s11['paths'], 320, 0.002),
        ('T9_WALL', 9, s9['paths'], 300, 0.002),
        ('T10_CORNER', 10, s10['paths'], 260, 0.002),
    ])
    finalize_and_report(a, 'yoke', base_code, base_drive, j, run_feed_plan=True, full_inspect=True)


def hub_z_and_normal(r: float):
    """Exact impeller hub profile (f15: R 14..17 Z -6..-26; f32: R 17..25 Z -26..-32; f14: R >= 25 Z -32)."""
    if r >= 25.0:
        return -32.0, (0.0, 0.0, 1.0)
    if r >= 17.0:
        z = -26.0 - 6.0 * (r - 17.0) / 8.0
        n = (0.6, 0.8)  # radial, z
        return z, (n[0], 0.0, n[1])
    z = -6.0 - 20.0 * (r - 14.0) / 3.0
    l = math.hypot(20.0, 3.0)
    return z, (20.0 / l, 0.0, 3.0 / l)


def plan_impeller(a: Replay):
    j = a(op='workpiece', key='impeller', optimized=True)
    base_code = j['code']
    base_drive = json.loads(json.dumps(j['setup']['drive']))
    j['setup']['drive']['full_tilt'] = True
    j['setup']['drive']['pockets'] = 16

    t9 = dict(j['setup']['tools'][6], id=9, diameter=0.5, flute=20.2, length=23.0,
              holder=18.0, shank=4.0, taper=0.0, ball=False)
    t10 = dict(j['setup']['tools'][7], id=10, diameter=1.0, flute=36.0, length=41.0,
               holder=18.0, shank=5.0, taper=1.8, ball=True)
    t11 = dict(j['setup']['tools'][7], id=11, diameter=0.4, flute=36.0, length=41.0,
               holder=18.0, shank=5.0, taper=1.8, ball=True)
    j['setup']['tools'].extend([t9, t10, t11])

    # 1. T9 Ø0.5 keyway micro-corners (clears STEP #34!)
    depth = j['setup']['height'] * 0.5 + 0.08
    off = -read(ROOT / 'reports/precision/step/impeller.json')['offset'][0]
    w, reach, d, clearance = 5.0, 10.3, 0.5, 0.002
    edge = w / 2 - d / 2 - clearance
    top = reach - d / 2 - clearance
    dist = 0.55

    def kw(reverse):
        sy = -1 if reverse else 1
        nc = start('KEYWAY MICRO T9 ' + ('B' if reverse else 'A'), 9, 14000)
        for sign in (-1, 1):
            x = off + edge * sign
            nc += [f'G0 X{x:.6f} Y{sy * (top - dist):.6f} Z5', 'G1 Z0.1 F120']
            for z in np.linspace(0.0, depth, math.ceil(depth / 0.35) + 1)[1:]:
                nc += [f'G1 Z{-z:.6f} F35', f'G1 Y{sy * top:.6f} F70',
                       f'G1 X{x - sign * dist:.6f}', f'G1 Y{sy * (top - dist):.6f}',
                       f'G1 X{x:.6f}']
            nc += ['G0 Z8']
        finish(nc)
        return '\n'.join(nc)

    j['code'] = j['code'].replace('AXIS_FLIP_X', kw(True) + '\nAXIS_FLIP_X')
    j['code'] = j['code'][:-4] + kw(False) + '\nM30\n'

    stl = str(MODELS / 'impeller/impeller.stl')
    a(op='reference', path=stl, setup=j['setup'], code=j['code'])
    geom = a(op='geometry')

    shape = Part.read(str(MODELS / 'impeller/impeller.step'))
    pairs = list(blade_faces(shape))

    # Stage A: T10 (Ø1.0 taper=1.8°) overhanging flank + wide deck shadow + hub cone (f32 R=17..25 & f15 R=15..17)
    flank_curves = []
    for pair, npt in zip(pairs, [120, 90]):
        face = pair[0]
        v_arr = np.linspace(0.0, 1.0, npt)
        pts0 = np.array([list(face.valueAt(1.0, s)) for s in v_arr]) - [0, 0, 39]
        pts1 = np.array([list(face.valueAt(2.0, s)) for s in v_arr]) - [0, 0, 39]
        h = pts1[:, 2] - pts0[:, 2]
        for z_t in [-31.4, -30.8, -30.0, -29.0, -27.8, -26.4, -24.8, -23.0, -21.0, -18.5, -15.5, -12.0]:
            u = np.ones(npt)
            for _ in range(6):
                pts = np.array([list(face.valueAt(ui, s)) for ui, s in zip(u, v_arr)]) - [0, 0, 39]
                u = np.clip(u + (z_t - pts[:, 2]) / h, 1.0, 2.0)
            pts = np.array([list(face.valueAt(ui, s)) for ui, s in zip(u, v_arr)]) - [0, 0, 39]
            norms = np.array([list(face.normalAt(ui, s)) for ui, s in zip(u, v_arr)])
            flank_curves.append(np.c_[pts, norms].tolist())
        # Wide overhanging deck shadow strips (off_d = 1.25, 1.85, 2.55 mm on Z=-32.0)!
        u = np.ones(npt)
        for _ in range(7):
            pts = np.array([list(face.valueAt(ui, s)) for ui, s in zip(u, v_arr)]) - [0, 0, 39]
            u = np.clip(u + (-32.0 - pts[:, 2]) / h, 1.0, 2.0)
        pts = np.array([list(face.valueAt(ui, s)) for ui, s in zip(u, v_arr)]) - [0, 0, 39]
        norms = np.array([list(face.normalAt(ui, s)) for ui, s in zip(u, v_arr)])
        rad = np.linalg.norm(pts[:, :2], axis=1)
        m = rad > 25.0
        if m.any():
            p_m, n_m = pts[m], norms[m]
            side = n_m[:, :2] / np.linalg.norm(n_m[:, :2], axis=1, keepdims=True)
            for off_d in (1.25, 1.85, 2.55):
                dp = p_m.copy()
                dp[:, :2] += side * off_d
                dp[:, 2] = -32.0
                flank_curves.append(np.c_[dp, np.tile([0.0, 0.0, 1.0], (len(dp), 1))].tolist())

    # Hub cone f32 (R=17..25, Z=-26..-32) + lower f15 (R=15.0..17.0, Z=-12.7..-26) azimuthal sweeps in 1 sector!
    ang_arr = np.radians(np.linspace(-6.0, 38.0, 48))
    for r_hub in list(np.linspace(15.2, 16.9, 6)) + list(np.linspace(17.15, 24.85, 14)):
        z_h, (nr, _, nz) = hub_z_and_normal(r_hub)
        pts = []
        for th in ang_arr:
            c, s = math.cos(th), math.sin(th)
            pts.append([r_hub * c, r_hub * s, z_h, nr * c, nr * s, nz])
        flank_curves.append(pts)

    # Stage B: T11 (Ø0.4 taper=1.8°) acute deck-to-blade root seam (#99/#103) + hub-to-blade root seam (R=15..25) + low flank!
    seam_curves = []
    for pair, npt in zip(pairs, [160, 120]):
        for face_idx, u0, du in [(0, 1.0, 1.0), (1, 4.0, -1.0)]:
            face = pair[face_idx]
            v_arr = np.linspace(0.0, 1.0, npt)
            p_lo = np.array([list(face.valueAt(u0, s)) for s in v_arr]) - [0, 0, 39]
            p_hi = np.array([list(face.valueAt(u0 + du, s)) for s in v_arr]) - [0, 0, 39]
            h = p_hi[:, 2] - p_lo[:, 2]
            # Solve intersection with exact hub+deck floor z_floor(r)!
            u = np.full(npt, u0)
            for _ in range(8):
                pts = np.array([list(face.valueAt(ui, s)) for ui, s in zip(u, v_arr)]) - [0, 0, 39]
                rads = np.linalg.norm(pts[:, :2], axis=1)
                z_fl = np.array([hub_z_and_normal(r)[0] for r in rads])
                u = np.clip(u + du * (z_fl - pts[:, 2]) / h, min(u0, u0 + du), max(u0, u0 + du))
            pts = np.array([list(face.valueAt(ui, s)) for ui, s in zip(u, v_arr)]) - [0, 0, 39]
            norms = np.array([list(face.normalAt(ui, s)) for ui, s in zip(u, v_arr)])
            rad = np.linalg.norm(pts[:, :2], axis=1)
            side = norms[:, :2] / np.linalg.norm(norms[:, :2], axis=1, keepdims=True)

            # 1) Outer flat deck root seam (rad > 24.8, Z=-32.0)
            m_deck = rad > 24.8
            if m_deck.any():
                p_d, s_d = pts[m_deck], side[m_deck]
                for off_d in ([0.08, 0.22, 0.42, 0.70, 1.05] if face_idx == 0 else [0.10, 0.28, 0.55]):
                    dp = p_d.copy()
                    dp[:, :2] += s_d * off_d
                    dp[:, 2] = -32.0
                    seam_curves.append(np.c_[dp, np.tile([0.0, 0.0, 1.0], (len(dp), 1))].tolist())

            # 2) Conical hub root seam (rad in [14.8, 25.0], along f15 & f32!)
            m_hub = (rad >= 14.8) & (rad <= 25.0)
            if m_hub.any():
                p_h, s_h = pts[m_hub], side[m_hub]
                for off_d in ([0.12, 0.35, 0.65] if face_idx == 0 else [0.15, 0.45]):
                    curve = []
                    for pt, sd in zip(p_h, s_h):
                        px, py = pt[0] + sd[0] * off_d, pt[1] + sd[1] * off_d
                        rr = math.hypot(px, py)
                        if rr < 14.5 or rr > 25.2:
                            continue
                        zh, (nr, _, nz) = hub_z_and_normal(rr)
                        curve.append([px, py, zh, nr * px / rr, nr * py / rr, nz])
                    if len(curve) >= 2:
                        seam_curves.append(curve)

            # 3) Very-low blade flank passes right above deck on BOTH faces
            if face_idx == 0:
                for z_t in [-31.82, -31.55]:
                    u2 = np.full(npt, u0)
                    for _ in range(6):
                        p2 = np.array([list(face.valueAt(ui, s)) for ui, s in zip(u2, v_arr)]) - [0, 0, 39]
                        u2 = np.clip(u2 + du * (z_t - p2[:, 2]) / h, 1.0, 2.0)
                    p2 = np.array([list(face.valueAt(ui, s)) for ui, s in zip(u2, v_arr)]) - [0, 0, 39]
                    n2 = np.array([list(face.normalAt(ui, s)) for ui, s in zip(u2, v_arr)])
                    m2 = np.linalg.norm(p2[:, :2], axis=1) > 24.8
                    if m2.any():
                        seam_curves.append(np.c_[p2[m2], n2[m2]].tolist())

    t0 = time.monotonic()
    s10 = a(op='solve_axis', tool=10, gap=0.002, allowance=0.006, max_tilt=75.0, a_step=5.0, curves=flank_curves)
    print(f'  [impeller solve T10 ({time.monotonic()-t0:.1f}s)] cov={s10["covered"]}/{s10["covered"]+s10["blocked"]} paths={len(s10["paths"])}', flush=True)
    t1 = time.monotonic()
    s11 = a(op='solve_axis', tool=11, gap=0.002, allowance=0.004, max_tilt=75.0, a_step=5.0, curves=seam_curves)
    print(f'  [impeller solve T11 ({time.monotonic()-t1:.1f}s)] cov={s11["covered"]}/{s11["covered"]+s11["blocked"]} paths={len(s11["paths"])}', flush=True)

    rot10 = list(rotate([np.array(p) for p in s10['paths']], 9))
    rot11 = list(rotate([np.array(p) for p in s11['paths']], 9))
    run_route_stages(a, j, geom, [
        ('T10_FLANK_HUB', 10, rot10, 280, 0.005),
        ('T11_SEAM_HUB', 11, rot11, 260, 0.005),
    ])
    finalize_and_report(a, 'impeller', base_code, base_drive, j, run_feed_plan=True, full_inspect=False)


def main():
    targets = sys.argv[1:] or ['rose', 'rocker', 'gear', 'barrel', 'yoke', 'impeller']
    a = Replay(DLL)
    try:
        for key in targets:
            t0 = time.monotonic()
            print(f'=== Planning AXIS 5.23: {key} ===', flush=True)
            if key in ('rose', 'rocker'):
                plan_air_only(a, key)
            elif key == 'gear':
                plan_gear(a)
            elif key == 'barrel':
                plan_barrel(a)
            elif key == 'yoke':
                plan_yoke(a)
            elif key == 'impeller':
                plan_impeller(a)
            else:
                raise ValueError(f'unknown key {key}')
            print(f'=== {key} done in {time.monotonic()-t0:.1f}s ===\n', flush=True)
    finally:
        a.close()


if __name__ == '__main__':
    main()
