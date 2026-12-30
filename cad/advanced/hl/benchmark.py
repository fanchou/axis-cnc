"""Regression of the seven bundled and four imported workpieces, on today's engine."""
import argparse
import json
import os
from pathlib import Path
import sys
import time
import traceback

from .replay import digest, encode, file_hash, isolated

HERE = Path(__file__).resolve().parents[1]
BUNDLED = ('plate', 'gear', 'barrel', 'rocker', 'rose', 'yoke', 'impeller')
IMPORTED = ('step', 'seat', 'saddle', 'bowl')
CASES = IMPORTED + BUNDLED
OPEN = {'yoke', 'impeller'}


def source_for(lib, key):
    if key in BUNDLED:
        return isolated(lib, 'sample', 180, key=key, optimized=key != 'plate')['data']
    raw = json.loads((HERE / 'validation' / f'{key}.axis').read_bytes())
    return isolated(lib, 'import', 180, **{k: raw[k] for k in ('code', 'geometry', 'setup')})['data']


def check(key, source, replay):
    v = replay['report']
    f = v['refine']
    checks = dict(
        binding=replay['project'] == digest(source),
        complete=replay['ended'] and replay['total'] > 0 and all(
            abs(r['time'] - replay['total']) < 0.001 for r in (v, f)),
        evidence=v['unavailable'] == [],
        alarms=all(r['alarm'] is None for r in (v, f)),
        solid=all(r['solid']['available'] and r['solid']['deep'] == 0 for r in (v, f)),
        fixture=all(r['support']['bodies'] == 1 and
                    r['support']['loose'] == r['support']['unsupported'] == 0 for r in (v, f)),
        transfer=replay['flip'] is None or v['transfer']['passed'] is True,
        lateral=all(v['lateral'][k]['available'] and v['lateral'][k]['refined']['factor'] == 4
                    for k in ('x', 'y')),
        sweep=v['routing'] is None or v['routing']['sweep']['passed'] is True,
        loads=max(v['process']['ratio'], f['peak_load']) <= 1,
        qualified=v['qualified'] is (key not in OPEN))
    return dict(key=key, project=replay['project'], qualified=v['qualified'],
                residual=[round(r['solid']['residual_mm3'], 6) for r in (v, f)],
                missing=[round(r['solid']['missing_mm3'], 6) for r in (v, f)],
                outside=[r['surface_band']['outside'] for r in (v, f)],
                normal={k: v['normal'][k] for k in ('high', 'deep', 'unresolved')},
                segments=replay['segments'], seconds=round(replay['total'], 4),
                failed=[k for k, valid in checks.items() if not valid])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--lib', type=Path, required=True)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--cases', choices=CASES, nargs='+', default=CASES)
    args = parser.parse_args()
    out, lib = args.out, args.lib.resolve()
    out.mkdir(parents=True, exist_ok=True)
    engine = file_hash(lib)
    report = dict(engine=engine, commit=os.environ.get('GITHUB_SHA'), cases=[],
                  independent_step='not supplied')
    for key in args.cases:
        start = time.monotonic()
        print('REPLAY', key, flush=True)
        try:
            source = source_for(lib, key)
            result = isolated(lib, 'inspect', 1200, source=source)
            if result['engine'] != engine:
                raise ValueError('engine changed')
            (out / f'{key}.json').write_bytes(encode(result))
            row = check(key, source, result['data'])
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
        ok = bool(faults) and not report['suite']['failed']
    except Exception:
        traceback.print_exc()
        ok = False
    ok = ok and all(not row['failed'] for row in report['cases'])
    report.update(passed=ok, full=tuple(args.cases) == CASES,
                  qualified=sum(r.get('qualified') is True for r in report['cases']))
    (out / 'summary.json').write_bytes(encode(report))
    print('RESULT', len(report['cases']), report['qualified'], ok, flush=True)
    return 0 if ok else 1


if __name__ == '__main__':
    sys.exit(main())
