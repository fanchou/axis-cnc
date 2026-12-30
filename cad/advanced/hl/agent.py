"""Offline, bounded impeller search, starting from the signed optimized workpiece."""
import argparse
from pathlib import Path
import time

from .benchmark import TARGETS, source_for
from .candidates import assembly, require
from .evidence import assess
from .experiment import write_new
from .proposals import mesh, propose
from .replay import Axis, digest, encode, file_hash, inspect, isolated

# Host permissions. Neither the generator nor any learned scores can edit these.
GAP = .002
MAX_SEGMENTS = 1_400_000


def quality(row):
    """Conservative gain across both grids. Break ties by shorter complete cycles."""
    if row.get('rejected'):
        return -1.
    return min(row['route']['removed'])


def next_trial(history):
    """Probe a different direction, then exploit the best observed direction and scale."""
    if not history:
        return dict(cross=False, budget=56, reach=2., clearance=.005)
    best = max(history, key=quality)
    old = best['params']
    if quality(best) <= 0 or best['blocked'] > best['covered']:
        return dict(cross=not history[-1]['params']['cross'], budget=56,
                    reach=1.5, clearance=min(.018, history[-1]['params']['clearance'] + .003))
    # Change one factor relative to the exploration arm for the third experiment.
    return dict(cross=not old['cross'] if len(history) == 1 else old['cross'],
                budget=90, reach=3., clearance=old['clearance'])


def generate(axis, source, regions, coarse, fine, segments, tool_id, budget, out):
    setup = source['setup']
    tool, = [t for t in setup['tools'] if t['id'] == tool_id]
    require(tool['profile'] == 'standard' and tool['ball'], 'expected a registered ball mill')
    require(regions['left_mm'] == setup['tolerance']['left_mm'] and
            fine['pitch'] < coarse['pitch'] == setup['pitch'], 'stock or tolerance mismatch')
    triangles = mesh(source['geometry'])
    history, candidates = [], []
    require(1 <= budget <= 3, 'proposal budget')
    for index in range(budget):
        params = next_trial(history)
        if any(t['params'] == params for t in history):
            params['budget'] = max(12, params['budget'] // 2)
            params['reach'] = max(1., params['reach'] * .5)
        traces, seeds = propose(triangles, regions['spans'], tool['diameter'], setup['pitch'], **params)
        row = dict(index=index, params=params, traces=len(traces), seeds=seeds,
                   covered=0, blocked=0, rejected='NO_CONTACT')
        history.append(row)
        if not traces:
            continue
        # The axis solver reads the target, not the mutable stock.
        solved = axis('solve_axis', tool=tool_id, curves=traces, gap=GAP, allowance=0,
                      max_tilt=77, a_step=10)
        row.update(covered=solved['covered'], blocked=solved['blocked'], rejected='NO_AXIS')
        if not solved['paths']:
            continue
        paths = sorted(solved['paths'], key=lambda path: path[0][-1])
        recipe = dict(op='route_plan', mode='simultaneous', tool=tool_id, paths=paths,
                      feed=180, min_mm3=.00001, split=1)
        assembly(setup, recipe)
        row['recipe'] = digest(recipe)
        write_new(out / f'route-{index}.json', recipe)
        # Reset both grids. A failed attempt must not consume the next trial's stock.
        axis('load', setup=setup, geometry=dict(source['geometry'], blank=coarse['blank']),
             code='G0 Z26\nG0 Z25\nM30\n')
        plan = axis('route_plan', options=[dict(tool=tool_id, paths=paths)],
                    fine_blank=fine['blank'], feed=recipe['feed'], min_mm3=recipe['min_mm3'],
                    split=recipe['split'])
        detail, = plan['options']
        row.update(route=detail, rejected=detail['reject'] or 'NO_GAIN')
        if plan['selected'] != tool_id or detail['reject'] or min(detail['removed']) <= 0:
            continue
        if detail['segments'] + segments + 8 > MAX_SEGMENTS:
            row['rejected'] = 'MOVE_LIMIT'
            continue
        require(detail['tool'] == tool_id and detail['sweep']['passed'] is True
                and detail['sweep']['blocked'] == 0 and detail['sweep']['margin_mm'] == GAP
                and plan['code'].rstrip().endswith('\nM30'), 'invalid route preview')
        row.update(rejected=None, code=digest(plan['code']))
        candidates.append((row, recipe, plan['code']))
        print('PREVIEW', index, len(paths), detail['removed'], quality(row), flush=True)
    write_new(out / 'screen.json', history)
    return sorted(candidates, key=lambda x: (-quality(x[0]), x[0]['route']['seconds']))


def run(lib, out, *, budget=3, verify=2):
    require(1 <= verify <= 3 and 1 <= budget <= 3, 'verification budget')
    out.mkdir(parents=True, exist_ok=False)
    engine = file_hash(lib)
    source = source_for(lib, 'impeller')
    require(digest(source) == TARGETS['impeller']['project'], 'unreviewed parent')
    started = time.monotonic()
    with Axis(lib) as axis:
        before = inspect(axis, source)
        write_new(out / 'before.json', before)
        base = assess(before, source)
        require(base['verdict'] == 'REST_REQUIRED' and not before['custom'], 'parent not eligible')
        scope = axis('rest_scope')
        prefix = source['code'].rstrip().rsplit('\n', 1)[0] + '\n'
        require(prefix.count('\n') + 1 == scope['end_line'], 'early terminator')
        regions = axis('rest_regions')
        require(regions['columns'] == base['metrics']['high']['base'], 'inconsistent residuals')
        coarse, fine = axis('rest_blank', fine=False), axis('rest_blank', fine=True)
        candidates = generate(axis, source, regions, coarse, fine, before['segments'], 11, budget, out)
    record = dict(engine=engine, parent=digest(source), stock=digest(regions),
                  baseline=base, checked=[], selected=None, verdict='NO_SOLUTION')
    for row, recipe, code in candidates[:verify]:
        project = dict(source, code=prefix + code)
        result = isolated(lib, 'inspect', 1200, source=project, start=scope['end_line'])
        require(result['engine'] == engine, 'engine changed')
        replay = result['data']
        decision = assess(replay, project, recipe=recipe, before=base['metrics'])
        report = replay['report']
        require(replay['segments'] <= MAX_SEGMENTS and report['routing'] is not None,
                'missing motion evidence')
        write_new(out / f"after-{row['index']}.json", replay)
        record['checked'].append(dict(index=row['index'], project=digest(project), **decision))
        if decision['verdict'] in ('PROGRESS', 'SIM_QUALIFIED'):
            record.update(selected=row['index'], verdict=decision['verdict'])
            # No NC installation or release, even on a simulation pass.
            break
        if decision['verdict'] == 'INCOMPLETE':
            record['verdict'] = 'INCOMPLETE'
            break
    record['wall_s'] = time.monotonic() - started
    write_new(out / 'decision.json', dict(record, checksum=digest(record)))
    print('RESULT', encode(record).decode(), flush=True)
    return record


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--lib', type=Path, required=True)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--budget', type=int, choices=(1, 2, 3), default=3)
    args = parser.parse_args()
    result = run(args.lib, args.out, budget=args.budget)
    raise SystemExit(0 if result['selected'] is not None else 1)
