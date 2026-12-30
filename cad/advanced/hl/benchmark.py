"""Regression of the seven bundled and four imported workpieces, on today's engine."""
import argparse
import json
import os
from pathlib import Path
import sys
import time
import traceback

from .evidence import assess
from .manifest import validate_probes
from .replay import Axis, NativeError, digest, encode, file_hash, isolated

HERE = Path(__file__).resolve().parents[1]
BUNDLED = ('plate', 'gear', 'barrel', 'rocker', 'rose', 'yoke', 'impeller')
IMPORTED = ('step', 'seat', 'saddle', 'bowl')
CASES = IMPORTED + BUNDLED
GOLDEN = json.loads(Path(__file__).with_name('baseline.json').read_bytes())


TARGETS = json.loads(Path(__file__).with_name('targets.json').read_bytes())


def source_for(lib, key, parent=False):
    if key in BUNDLED:
        return isolated(lib, 'sample', 180, key=key, optimized=key != 'plate',
                        hl_parent=parent)['data']
    raw = json.loads((HERE / 'validation' / f'{key}.axis').read_bytes())
    return isolated(lib, 'import', 180, **{k: raw[k] for k in ('code', 'geometry', 'setup')})['data']


def check(key, source, replay, probes=None, *, repaired=False):
    v = replay['report']
    f = v['refine']
    decision = assess(replay, source, probes=probes)
    gate = decision['verdict']
    expected = {'impeller': 'BLOCKED', 'yoke': 'REST_REQUIRED'}.get(key, 'SIM_QUALIFIED')
    prior = GOLDEN['cases'][key]
    sweep = None if v['routing'] is None else v['routing']['sweep']
    if repaired:
        prior = TARGETS[key]
        expected = 'SIM_QUALIFIED' if prior['qualified'] else 'REST_REQUIRED'
    # A known negative control must remain blocked for the same reasons.
    # Require an explicit baseline review for any toolpath/fixture change.
    normal = {k: v['normal'][k] for k in ('high', 'deep', 'unresolved')}
    outside = [r['surface_band']['outside'] for r in (v, f)]
    stable = all(abs(r['solid'][name + '_mm3'] - limit) <= .00001
                 for name in ('residual', 'missing')
                 for r, limit in zip((v, f), prior[name], strict=True))
    checks = dict(
        gate=gate == expected,
        known_block=(decision['reasons'] == [] if repaired else
                     key != 'impeller' or set(decision['reasons']) == {'ROUTING', 'normal_UNRESOLVED'}),
        project=prior['project'] == replay['project'] and prior['segments'] == replay['segments'],
        timing=abs(prior['seconds'] - replay['total']) < .001,
        flex=abs(prior['flex_um'] - v['process']['flex_um']) < .001,
        geometry=stable and normal == prior['normal'] and outside == prior['outside'],
        probes=probes is None or all(replay['probes'][k] == 0 for k in ('high', 'deep', 'unresolved')),
        binding=replay['project'] == digest(source),
        complete=replay['ended'] and f['ended'] and replay['total'] > 0 and f['total'] > 0
        and abs(v['time'] - replay['total']) < .001 and abs(f['time'] - f['total']) < .001,
        evidence=v['unavailable'] == [],
        alarms=all(r['alarm'] is None for r in (v, f)),
        solid=all(r['solid']['available'] and r['solid']['deep'] == 0 for r in (v, f)),
        fixture=all(r['support']['bodies'] == 1 and
                    r['support']['loose'] == r['support']['unsupported'] == 0 for r in (v, f)),
        transfer=replay['flip'] is None or v['transfer']['passed'] is True,
        lateral=all(v['lateral'][k]['available'] and v['lateral'][k]['refined']['factor'] == 4
                    for k in ('x', 'y')),
        sweep=sweep == prior['sweep'],
        loads=max(v['process']['ratio'], f['peak_load']) <= 1,
        qualified=v['qualified'] is prior['qualified'])
    if repaired:
        checks['all_views'] = {k: decision['metrics']['high'][k] for k in prior['high']} == prior['high']
    return dict(key=key, gate=gate, reasons=decision['reasons'],
                probes=replay.get('probes'), project=replay['project'], qualified=v['qualified'],
                residual=[round(r['solid']['residual_mm3'], 6) for r in (v, f)],
                missing=[round(r['solid']['missing_mm3'], 6) for r in (v, f)],
                outside=outside, normal=normal, sweep=sweep, high=decision['metrics'].get('high'),
                segments=replay['segments'], seconds=round(replay['total'], 4),
                failed=[k for k, valid in checks.items() if not valid])


def paired(key, parent, before, source, after, probes=None):
    """The two original negative controls still have to reproduce, including the T9 failure."""
    original = check(key, parent, before, probes)
    candidate = check(key, source, after, probes, repaired=True)
    candidate['parent'] = original
    old = assess(before, parent, probes=probes)['metrics']
    decision = assess(after, source, probes=probes, before=old)
    a, b = parent['setup'], source['setup']
    v, w = before['report'], after['report']
    extra = TARGETS[key]['added_tools']
    checks = dict(
        original=not original['failed'],
        geometry_locked=source['geometry'] == parent['geometry'],
        setup_locked=b == dict(a, tools=a['tools'] + extra),
        feedback=decision['verdict'] in ('PROGRESS', 'SIM_QUALIFIED'),
        continuous=candidate['sweep']['passed'] is True and candidate['sweep']['blocked'] == 0
        and candidate['sweep']['margin_mm'] == .002,
        lower_residual=all(x - y >= .001 for x, y in zip(old['residual'],
                            decision['metrics']['residual'], strict=True)),
        lower_outside=all(candidate['high'][k] < original['high'][k]
                          for k in ('base', 'fine', 'x', 'y', 'adaptive')),
        no_new_shortage=all(y <= x + 1e-6 for x, y in zip(old['missing'],
                             decision['metrics']['missing'], strict=True)),
        normal_resolved=candidate['normal']['unresolved'] == 0,
        load=w['process']['ratio'] <= v['process']['ratio'] + 1e-8
        and w['refine']['peak_load'] <= v['refine']['peak_load'] + 1e-8,
        deflection=w['process']['flex_um'] <= v['process']['flex_um'] + 1e-6)
    candidate['failed'].extend(k for k, valid in checks.items() if not valid)
    candidate['feedback'] = decision['verdict']
    return candidate


def verify_segments(lib, key, source, original, probes, out):
    """Additional parity check. Never substitute the segmented result for the benchmark."""
    normal = original['data']
    if normal['custom']:
        if key != 'plate':
            raise ValueError('unexpected custom benchmark stock')
        with Axis(lib) as axis:
            try:
                axis('load', **source, segmented=True)
            except NativeError as exc:
                if '分段执行需要完整程序与原始规则毛坯' not in str(exc):
                    raise
                return dict(mode='CUSTOM_STOCK_REJECTED', failed=[])
        raise ValueError('an imported stock was accepted as a segmented blank')
    extra = isolated(lib, 'inspect', 1200, source=source, probes=probes, segmented=True)
    (out / f'{key}-segmented.json').write_bytes(encode(extra))
    result = extra['data']
    row = check(key, source, result, probes, repaired=key in ('yoke', 'impeller'))
    a, b = normal['report'], result['report']
    failed = list(row['failed'])
    if extra['engine'] != original['engine']:
        failed.append('engine')
    if assess(normal, source, probes=probes) != assess(result, source, probes=probes):
        failed.append('decision or metrics')
    for field in ('volume', 'old_volume'):
        if abs(a['refine'][field]-b['refine'][field]) > 1e-6:
            failed.append(field)
    return dict(mode='SEGMENTED', failed=failed, gate=row['gate'],
                execution=b['execution'], fine=b['refine']['execution'])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--lib', type=Path, required=True)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--step-dir', type=Path,
                        help='Optional directory of original <key>.step and <key>.json probe pairs')
    parser.add_argument('--cases', choices=CASES, nargs='+', default=CASES)
    parser.add_argument('--verify-segments', action='store_true',
                        help='Also replay regular stock by page and reject segmented imported stock')
    args = parser.parse_args()
    out, lib = args.out, args.lib.resolve()
    if len(args.cases) != len(set(args.cases)):
        parser.error('duplicate case')
    out.mkdir(parents=True, exist_ok=False)
    engine = file_hash(lib)
    report = dict(engine=engine, baseline=GOLDEN['commit'], commit=os.environ.get('GITHUB_SHA'), cases=[],
                  independent_step='not supplied')
    for key in args.cases:
        start = time.monotonic()
        print('REPLAY', key, flush=True)
        try:
            source = source_for(lib, key)
            probes = None
            if args.step_dir:
                probes = json.loads((args.step_dir / f'{key}.json').read_bytes())
                if file_hash(args.step_dir / f'{key}.step') != probes['step']:
                    raise ValueError('STEP hash mismatch')
                validate_probes(source, probes, digest(probes))
            result = isolated(lib, 'inspect', 1200, source=source, probes=probes)
            if result['engine'] != engine:
                raise ValueError('engine changed')
            (out / f'{key}.json').write_bytes(encode(result))
            if key in ('yoke', 'impeller'):
                parent = source_for(lib, key, parent=True)
                base = isolated(lib, 'inspect', 1200, source=parent, probes=probes)
                if base['engine'] != engine:
                    raise ValueError('parent engine changed')
                (out / f'{key}-parent.json').write_bytes(encode(base))
                row = paired(key, parent, base['data'], source, result['data'], probes)
            else:
                row = check(key, source, result['data'], probes)
            if args.verify_segments:
                extra = verify_segments(lib, key, source, result, probes, out)
                row['segmented'] = extra
                row['failed'].extend('segmented ' + issue for issue in extra['failed'])
        except Exception as exc:
            traceback.print_exc()
            row = dict(key=key, failed=[str(exc)])
        row['wall_s'] = round(time.monotonic() - start, 2)
        report['cases'].append(row)
        print('CASE', encode(row).decode(), flush=True)
        (out / 'summary.json').write_bytes(encode(report))
    try:
        suite = isolated(lib, 'suite', 600)['data']['cases']
        (out / 'suite.json').write_bytes(encode(suite))
        faults = [x for x in suite if x['stop'] is not None]
        report['suite'] = dict(count=len(suite), faults=len(faults),
                               failed=[x['slug'] for x in suite if not x['ok']])
        print('SUITE', report['suite'], flush=True)
        required = {'rapid-stop', 'jaw', 'shank', 'travel'}
        ok = required <= {x['slug'] for x in faults} and not report['suite']['failed']
    except Exception:
        traceback.print_exc()
        ok = False
    ok = ok and all(not row['failed'] for row in report['cases'])
    if args.step_dir:
        report['independent_step'] = sum((r.get('probes') or {}).get('count', 0) for r in report['cases'])
    report.update(passed=ok, full=tuple(args.cases) == CASES,
                  qualified=sum(r.get('qualified') is True for r in report['cases']))
    (out / 'summary.json').write_bytes(encode(report))
    print('RESULT', len(report['cases']), report['qualified'], ok, flush=True)
    return 0 if ok else 1


if __name__ == '__main__':
    sys.exit(main())
