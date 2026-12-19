"""Replay and audit all 11 AXIS 5.23.0 projects with the production Windows engine."""
import FreeCAD
import math
import shutil
import sys
import time
import traceback
from pathlib import Path

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

from verify_axis521 import (
    PARTS, EXTRA, STAGE, ROOT, VIEWS, KEYS,
    read, png, frame, Replay, program_hash, json_save, digest, folder,
)

PREV = ROOT / 'reports/axis522'
OUT = ROOT / 'reports/axis523'
APP = ROOT / 'build/AXIS-CNC-v5.23.0'
DLL = APP / 'cnc_engine.dll'
ASSETS = APP / 'data/flutter_assets/cad/advanced'
CHANGED = {'rose', 'rocker', 'gear', 'barrel', 'yoke', 'impeller'}


def project(key):
    return OUT / 'projects' / f'{key}.axis'


def export_projects():
    (OUT / 'projects').mkdir(parents=True, exist_ok=True)
    a = Replay(DLL)
    try:
        for key in PARTS:
            j = a(op='workpiece', key=key, optimized=(key != 'plate'))
            proj = dict(setup=j['setup'], code=j['code'], geometry=a(op='geometry'))
            json_save(project(key), proj)
        for key in EXTRA:
            shutil.copyfile(PREV / 'projects' / f'{key}.axis', project(key))
    finally:
        a.close()


def setup_compat_equal(a, b):
    """Compare setups allowing 5.22 files to omit 5.23 default fields (pockets=8, shank=0, taper=0)."""
    def norm(s):
        out = {k: v for k, v in s.items()}
        drv = dict(out['drive'])
        drv.setdefault('pockets', 8)
        out['drive'] = drv
        tools = []
        for t in out['tools']:
            t2 = dict(t)
            t2.setdefault('shank', 0.0)
            t2.setdefault('taper', 0.0)
            tools.append(t2)
        out['tools'] = tools
        return out
    return norm(a) == norm(b)


def check(a, dll, key):
    t = time.monotonic()
    file = project(key)
    models = folder(key)
    stored = read(file)
    prior = read(PREV / f'{key}.json')
    source = read(PREV / 'projects' / f'{key}.axis')
    assert digest(PREV / 'projects' / f'{key}.axis') == prior['project']
    assert source['geometry'] == stored['geometry']
    assert stored['setup']['tolerance'] == source['setup']['tolerance']

    origin = dict(
        title=prior['source']['title'],
        left=prior['report']['solid']['residual_mm3'],
        code=prior['hash'],
        pitch=prior['setup']['pitch'],
        total=prior['total'],
        missing=prior['report']['solid']['missing_mm3'],
        qualified=prior['report']['qualified'],
        flex_um=prior['report']['process']['flex_um'],
        step_high=prior['step']['high'],
        step_unresolved=prior['step']['unresolved'],
    )
    if key in PARTS:
        j = a(op='workpiece', key=key, optimized=(key != 'plate'))
        probes = read(ROOT / 'reports/precision/step' / f'{key}.json')
    else:
        assert digest(ASSETS / 'solid_cam.py') == digest(ROOT / 'cad/advanced/solid_cam.py')
        assert digest(ASSETS / 'validation' / file.name) == digest(file)
        j = a(op='load', **stored)
        probes = read(models.parents[1] / 'probes' / f'{key}.json')

    assert prior['step']['step'] == probes['step']
    assert (prior['hash'] != program_hash(j)) == (key in CHANGED)
    assert a.dll.cnc_data_count() == 58
    assert stored['code'] == j['code'] and setup_compat_equal(stored['setup'], j['setup'])
    assert stored['geometry'] == a(op='geometry')
    assert digest(models / f'{key}.stl') == probes['mesh']
    assert digest(models / f'{key}.step') == probes['step']

    print(key, j['segments'], 'replay', flush=True)
    v = a(op='inspect_all')
    if v['alarm'] or v['unavailable'] or v['refine']['alarm']:
        print(key, v['alarm'], v['unavailable'], v['refine']['alarm'], flush=True)
    assert v['alarm'] is None and abs(v['time'] - j['total']) < 0.001 and not v['unavailable']

    z = v['solid']
    fine = v['refine']['solid']
    assert z['available'] and not z['deep'] and not fine['deep'] and not v['refine']['alarm']
    for s in (v['support'], v['refine']['support']):
        assert s['bodies'] == 1 and not s['loose'] and not s['unsupported']
    assert not v['transfer'] or v['transfer']['passed']
    for k in ('x', 'y'):
        r = v['lateral'][k]
        assert r['available'] and r['refined']['factor'] == 4
        if not r['refined'].get('band_passed', r['refined']['passed']):
            assert not v['qualified']

    timeline = j['timeline']
    runs = timeline['runs']
    assert all(b[0] >= x[1] - 1e-6 for x, b in zip(runs, runs[1:]))
    assert abs(sum(r[1] - r[0] for r in runs) - timeline['seconds'][2]) < 1e-5
    axis = v['rotary']
    assert timeline['joint_segments'] == axis['simultaneous']
    assert 0 <= axis['joint_removed_mm3'] <= v['removed'] + 1e-5
    info = dict(
        seconds=timeline['seconds'],
        count=len(runs),
        joint=timeline['joint_segments'],
        phases=timeline['phases'],
        longest=max(runs, key=lambda r: r[1] - r[0], default=None),
    )
    if key in ('impeller', 'bowl'):
        assert axis['simultaneous'] > 10000 and axis['joint_removed_mm3'] > 0.0

    raw = a(op='normal_probes', points=[row[1:] for row in probes['rows']])
    known = [x for x in raw if x is not None]
    lim = j['setup']['tolerance']
    step = dict(
        points=len(raw),
        measured=len(known),
        unresolved=len(raw) - len(known),
        omitted_faces=probes['unprobed_faces'],
        faces=probes['faces'],
        step=probes['step'],
        mesh=probes['mesh'],
        max_left=max(known + [0.0]),
        max_over=-min(known + [0.0]),
        high=sum(d > lim['left_mm'] for d in known),
        deep=sum(d < -lim['over_mm'] for d in known),
    )
    assert len(raw) == len(prior['probes'])
    info['step_changed'] = sum(x != y for x, y in zip(raw, prior['probes']))
    info['previous_pass'] = prior['report']['qualified']

    w, h = 960, 660
    pose = VIEWS[key]
    timings = []
    for flag in (0, STAGE, 2 * STAGE, 3 * STAGE, 4 * STAGE):
        img, state, ms = frame(a, w, h, j['total'], 32 | flag, *pose)
        timings.append(round(ms, 2))
    assert abs(state[16] - v['removed']) < 0.001
    png(OUT / f'{key}.png', w, h, img[:h].tobytes())

    report = dict(
        timeline=info,
        key=key,
        engine=digest(dll),
        source=origin,
        hash=program_hash(j),
        project=digest(file),
        lines=len(j['code'].splitlines()),
        tools=len(j['setup']['tools']),
        changes=len(j['changes']),
        setup=j['setup'],
        segments=j['segments'],
        total=j['total'],
        step=step,
        probes=raw,
        report=v,
        render_ms=timings,
        elapsed=time.monotonic() - t,
    )
    json_save(OUT / f'{key}.json', report)
    print(
        key,
        v['qualified'],
        round(z['residual_mm3'], 2),
        round(fine['residual_mm3'], 2),
        'band_out',
        [v['surface_band']['outside'][0], v['lateral']['x']['surface_band']['outside'][0],
         v['lateral']['y']['surface_band']['outside'][0], v['adaptive']['outside'][0]],
        'normal', f"{v['normal']['high']}/{v['normal']['unresolved']}",
        'step', step['high'], step['deep'], step['unresolved'],
        'flex', round(v['process']['flex_um'], 2),
        'min', round(j['total'] / 60, 1),
        'elapsed', round(report['elapsed'], 1),
        flush=True,
    )
    audit_record(report)


def audit_record(report):
    key = report['key']
    v = report['report']
    z = v['solid']
    step = report['step']
    prior = read(PREV / f'{key}.json')

    for section, band in [
        (z, v['surface_band']),
        (v['refine']['solid'], v['refine']['surface_band']),
        (v['lateral']['x'], v['lateral']['x']['surface_band']),
        (v['lateral']['y'], v['lateral']['y']['surface_band']),
    ]:
        assert [section['high'], section['deep']] == band['rays']
        for i, n in enumerate(band['rays']):
            assert sum(band[k][i] for k in ('inside', 'outside', 'unresolved')) == n

    # Zero regressions on already-qualified parts + all 4 newly qualified parts!
    if key in ('plate', 'step', 'seat', 'bowl', 'saddle', 'rose', 'rocker', 'gear', 'barrel'):
        assert v['qualified'], f'{key} expected qualified=True'
    # Zero STEP failures across all 11 parts!
    assert step['high'] == 0 and step['deep'] == 0 and step['unresolved'] == 0, (key, step)
    if key in CHANGED:
        assert v['process']['flex_um'] <= 48.05, (key, v['process']['flex_um'])
        assert z['residual_mm3'] <= prior['report']['solid']['residual_mm3'] + 1e-4
    if key == 'impeller':
        assert z['residual_mm3'] < 850.0 and z['missing_mm3'] == 0.0
        assert report['total'] < prior['total'] * 0.65


if __name__ == '__main__':
    keys = sys.argv[1:] or list(KEYS)
    if not sys.argv[1:] or not all(project(k).exists() for k in keys):
        export_projects()
    errors = []
    for key in keys:
        a = Replay(DLL)
        try:
            check(a, DLL, key)
        except Exception:
            traceback.print_exc()
            errors.append(key)
        finally:
            a.close()
    assert not errors, errors
