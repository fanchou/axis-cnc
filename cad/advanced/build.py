"""Rebuild the six designs with text2CAD and a separate FreeCAD interpreter.
Run python build.py --help to configure the executable paths.
"""
import argparse
import json
import math
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
from concurrent.futures import ThreadPoolExecutor

HERE = Path(__file__).resolve().parent
MODELS = HERE / 'models'
DESIGNS = json.loads((HERE / 'designs.json').read_text(encoding='utf8'))


def make_base(key, p):
    # Text2CAD inputs use the lower-left corner for plates, the axis for discs.
    spec = dict(schema_version="text2cad.part_dsl.v1", part_id=key, units='mm',
                parameters={}, features=[], outputs={'step': 'artifacts/part.step', 'glb': None})
    def value(name, v):
        spec['parameters'][name] = dict(source='assumption', value=float(v))
        return name

    def op(name, kind, **args):
        if 'size' in args:
            args['size'] = [value(f'{name}_d{i}', v) for i, v in enumerate(args['size'])]
        if 'diameter' in args:
            args['diameter'] = value(name + '_diameter', args['diameter'])
        spec['features'].append(dict(id=name, op=kind, failure_policy='hard_fail', **args))

    h = p.get('base', p.get('width'))
    stock = 'stock'
    x = y = 0
    if 'length' in p:
        op(stock, 'box_solid', size=[p['length'], p['width'], h])
        x, y = p['length']/2, p['width']/2
    else:
        if key == 'gear':
            d = p['module'] * (p['teeth'] - 2.5)
        elif key == 'barrel':
            d = p['flange_d']
        else:
            d = p['diameter']
        op(stock, 'cylinder', size=[h], diameter=d)

    def hole(name, u, v, dia):
        nonlocal stock
        op(name, 'cylinder', size=[h+2], diameter=dia, origin=[x+u, y+v, -1])
        op('drill_' + name, 'cut', operands=[stock, name])
        stock = 'drill_' + name

    if 'bore' in p:
        hole('bore', 0, 0, p['bore'])
    if key == 'plate':
        for i, (u, v) in enumerate(plate_bolts()):
            hole(f'bolt_{i}', u, v, p['screw_d'])
        for sign, name in [(1,'inlet'), (-1,'outlet')]:
            hole(name, -56, sign*(p['lanes']-1)*p['pitch']/2, p['port_d'])
    elif key == 'barrel':
        for i in range(8):
            a = math.tau*i/8
            hole(f'foot_{i}', 54*math.cos(a), 54*math.sin(a), 5.5)
    elif key == 'yoke':
        for i, (u,v) in enumerate(yoke_bolts()):
            hole(f'foot_{i}', u, v, p['foot_bore'])
    elif key == 'rocker':
        for i,(u,v,_) in enumerate(rocker_points()):
            hole(f'pivot_{i}', u, v, (p['pivot_d'],p['small_d'],p['end_d'])[i])
    return spec


def plate_bolts():
    return [(x,y) for x in [-73.5,73.5] for y in [-47,-16,16,47]] + [
        (x,y) for x in [-28,28] for y in [-47,47]]


def yoke_bolts():
    return [(x,y) for x in [-60,60] for y in [-37,37]]


def rocker_points():
    return [(-57,-28,24),(61,-28,17),(-21,37,19)]


def make_part(key, args, work):
    dest = MODELS / key
    dest.mkdir(exist_ok=True, parents=True)
    root = work / key
    (root / 'fixtures').mkdir(parents=True, exist_ok=True)
    if not args.finish_only:
        fixture = root / 'fixtures' / (key+'.part.cad.json')
        fixture.write_text(json.dumps(make_base(key, DESIGNS[key]), ensure_ascii=False, indent=2)+'\n',
                           encoding='utf8')
        env = os.environ.copy()
        env['PATH'] = str(Path(args.dll).resolve())+os.pathsep+env['PATH']
        run = subprocess.run([str(Path(args.kernel).resolve()), 'kernel-fixture', key],
                             cwd=root, env=env, capture_output=True)
        log = (run.stdout+run.stderr).decode('utf8', errors='replace')
        match = re.search(r'runs[\\/]([a-z0-9-]+)', log)
        if run.returncode or not match:
            raise RuntimeError(log[-1300:])
        artifacts = root / 'runs' / match[1]
        report = artifacts / 'validation' / 'brep_report.json'
        check = json.loads(report.read_text(encoding='utf8'))
        if not (check['passed'] and check['solid_count']==1 and check['closed_shell']):
            raise RuntimeError(f'{key}: invalid initial solid')
        shutil.copy(fixture, dest / fixture.name)
        shutil.copy(report, dest / 'text2cad-check.json')
        shutil.copy(artifacts / 'artifacts' / 'part.step', dest / 'base.step')
        print(f'{key}: text2CAD OK', flush=True)
    if not args.base_only:
        finish(args, key, root)


def finish(args, key, root):
    env = dict(os.environ, PYTHONIOENCODING='utf-8', PYTHONDONTWRITEBYTECODE='1')
    run = subprocess.run([str(Path(args.freecad).resolve()), str(HERE / 'finish.py'), key, str(root)],
                         env=env, capture_output=True)
    log = (run.stdout+run.stderr).decode('utf8',errors='replace').replace('\r','\n')
    if run.returncode:
        print(key, log[-1450:], flush=True)
        raise RuntimeError(f'{key} FreeCAD exited {run.returncode}')
    print(f'{key} FreeCAD OK', flush=True)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('parts', nargs='*', help='model keys from designs.json (all by default)')
    ap.add_argument('--kernel', default=HERE.parents[2]/'text2cad-agent/target/release/text2cad.exe')
    ap.add_argument('--dll', default='C:/tmp/text2cad-vcpkg/installed/x64-windows/bin')
    ap.add_argument('--freecad', default='H:/software/freecad/bin/python.exe')
    ap.add_argument('--jobs',type=int,default=3)
    group = ap.add_mutually_exclusive_group()
    group.add_argument('--finish-only',action='store_true',help='use supplied base.step files')
    group.add_argument('--base-only',action='store_true')
    args = ap.parse_args()
    keys = args.parts or list(DESIGNS)
    if not all(k in DESIGNS for k in keys):
        ap.error('Use: ' + ', '.join(DESIGNS))
    with tempfile.TemporaryDirectory(prefix='ax5cad-') as tmp:
        with ThreadPoolExecutor(max_workers=args.jobs) as pool:
            list(pool.map(lambda k: make_part(k,args,Path(tmp)), dict.fromkeys(keys)))
        if not args.base_only and all((MODELS/k/(k+'.step')).exists() for k in DESIGNS):
            finish(args, 'catalog', Path(tmp))


if __name__=='__main__':
    main()
