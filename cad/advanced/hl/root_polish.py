"""Try a compound T13 suffix. Only an independent whole replay may accept it."""
import argparse
import base64
import tempfile
from pathlib import Path

from .candidates import assembly, require
from .evidence import assess
from .experiment import read, write_new
from .proposals import mesh, propose
from .replay import Axis, digest, file_hash
from .root_batch import (SEED, RESERVE, feedback, floor_lanes, inspect_all, ordered,
                         preview, replenish, ridges)


def contacts(axis, tri, regions, tool, pass_id):
    """Alternate principal and cross directions on small residual patches."""
    spans = regions['spans']
    traces = []
    for i in range(0, len(spans), 220):
        batch, _ = propose(tri, spans[i:i+220], tool['diameter'], .09 if not pass_id else .075,
                           budget=256, clearance=(.0065, .0055, .009)[pass_id],
                           cross=pass_id == 1, reach=1.25 if pass_id else 2.)
        traces.extend(batch)
    if not traces:
        return []
    solved = axis('solve_axis', curves=traces, tool=tool['id'], max_tilt=75,
                  gap=RESERVE, allowance=0, a_step=7 if pass_id else 10)
    require(solved['covered'] + solved['blocked'] == sum(map(len, traces)),
            'incomplete orientation search')
    return ordered(solved['paths'])


def patch_plan(axis, source, stocks, tool, paths, split):
    setup = source['setup']
    coarse, fine = stocks
    axis('load', setup=setup, code='G0 Z26\nG0 Z25\nM30\n',
         geometry=dict(source['geometry'], blank=coarse['blank']))
    recipe = dict(mode='simultaneous', op='route_plan', tool=tool['id'], paths=paths,
                  feed=4, min_mm3=.00001, split=split)
    require(assembly(setup, recipe) == tool, 'different assembly')
    plan = axis('route_plan', options=[dict(tool=tool['id'], paths=paths)],
                fine_blank=fine['blank'], reserve_mm=RESERVE,
                **{k: recipe[k] for k in ('feed', 'min_mm3', 'split')})
    row, = plan['options']
    if plan['selected'] is None:
        return recipe, row, None
    require(row['tool'] == plan['selected'] == tool['id'] and not row['reject']
            and row['tally']['accepted'] > 0 and len(row['removed']) == 2
            and min(row['removed']) > 0 and row['sweep']['passed'] and not row['sweep']['blocked']
            and row['sweep']['margin_mm'] == RESERVE and plan['code'].rstrip().endswith('\nM30'),
            'patch sweep')
    return recipe, row, plan['code']


def refined_regions(axis, source, stock):
    """Project the original STL at the independent fine pitch before mapping that IPW."""
    setup = source['setup']
    require(0 < stock['pitch'] < setup['pitch'], 'missing refined stock')
    setup = dict(setup, pitch=stock['pitch'])
    original = source['geometry']['stl']
    hold = 'G0 Z26\nG0 Z25\nM30\n'
    # The cached surface in the original project is sampled at coarse pitch.
    # Rebuild it with the native STL importer. A custom IPW is for planning only.
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / 'reference.stl'
        path.write_bytes(base64.b64decode(original, validate=True))
        axis('reference', path=str(path), setup=setup, code=hold)
        geometry = axis('geometry')
    require(geometry['stl'] == original, 'changed fine reference')
    job = axis('load', setup=setup, code=hold, geometry=dict(geometry, blank=stock['blank']))
    require(job['custom'] and job['setup'] == setup, 'wrong fine stock')
    regions = axis('rest_regions')
    require(regions['left_mm'] == setup['tolerance']['left_mm'], 'wrong refined tolerance')
    return regions


def propose_suffix(lib, source, tool, out, *, fine=False):
    """Untrusted candidate generation. IPWs are temporary, never reused for acceptance."""
    tri, tried, steps, recipes = mesh(source['geometry']), set(), [], []
    draft = source
    # First try tangent and adjacent floor passes. Then solve independent
    # five-axis contacts at the remaining stock islands and transition faces.
    passes = [(ridges, .0065, 2., 240), (ridges, .0065, 2., 768),
              (floor_lanes, .0065, 2., 768), (floor_lanes, .0065, 2., 768),
              (ridges, .0045, 1., 768)]
    prefix = source['code'].rstrip().rsplit('\n', 1)[0]+'\n'
    for i in range(len(passes)+3+int(fine)):
        refined = i == len(passes)+3
        with Axis(lib) as axis:
            job = axis('load', **draft, segmented=True)
            require(job['code'] == draft['code'] and job['setup'] == source['setup']
                    and job['ended'] and not job['custom'], 'draft binding')
            regions = axis('rest_regions')
            require(regions['left_mm'] == source['setup']['tolerance']['left_mm'], 'tolerance')
            if not regions['spans'] and not refined:
                continue
            base, last = draft['code'].rstrip().rsplit('\n', 1)
            require(last == 'M30' and base.count('\n')+2 == axis('rest_scope')['end_line'],
                    'invalid end of draft')
            if refined:
                family = 'fine_roots'
                stocks = [axis('rest_blank', fine=k) for k in (False, True)]
                regions = refined_regions(axis, draft, stocks[1])
                tilt = 3.
                fresh = (ridges(tri, regions, tool, .0055)
                         + floor_lanes(tri, regions, tool, .0055))[:2048]
                if not fresh:
                    continue
            elif i < len(passes):
                strategy, offset, tilt, limit = passes[i]
                roots = strategy(tri, regions, tool, offset)
                fresh = [r for r in roots if (offset, *r['faces'], r.get('band')) not in tried][:limit]
                if not fresh:
                    continue
                tried.update((offset, *r['faces'], r.get('band')) for r in fresh)
                family = strategy.__name__
            else:
                family = 'contacts'
                paths = contacts(axis, tri, regions, tool, i-len(passes))
                if not paths:
                    continue
            if not refined:
                stocks = [axis('rest_blank', fine=k) for k in (False, True)]
            require(stocks[0]['pitch'] == source['setup']['pitch'] > stocks[1]['pitch'], 'grid')
            if refined or i < len(passes):
                recipe, row, code = preview(axis, draft, stocks, tool, fresh, tilt)
            else:
                recipe, row, code = patch_plan(axis, draft, stocks, tool, paths, int(i > len(passes)))
        step = dict(stage=i+1, family=family, parent=digest(draft), stock=digest(regions),
                    columns=regions['columns'], tally=row['tally'], removed=row['removed'],
                    reject=row['reject'])
        steps.append(step)
        print('DRAFT', step, flush=True)
        write_new(out / f'stage-{i+1:02d}.json', dict(recipe=recipe, preview=row))
        if code:
            draft = dict(draft, code=base+'\n'+code)
            recipes.append(recipe)
    require(recipes and draft['code'].startswith(prefix) and
            any(s['family'] == 'contacts' and s['tally']['accepted'] and not s['reject']
                for s in steps), 'no additional contact')
    return prefix, draft['code'][len(prefix):], steps, recipes[-1]


def run(lib, out, *, fine=False):
    out.mkdir(parents=True, exist_ok=False)
    engine, seed = file_hash(lib), read(SEED)
    source = replenish(lib, engine, seed)
    before = inspect_all(lib, engine, source)
    write_new(out / 'before.json', before)
    current = assess(before, source)
    require(current['verdict'] == 'REST_REQUIRED' and before['segments'] == seed['segments']
            and current['metrics'] == seed['metrics'], 'reviewed prefix changed')
    prefix, code, stages, recipe = propose_suffix(lib, source, seed['tool'], out, fine=fine)
    start = prefix.count('\n')+1
    log = dict(engine=engine, seed=digest(source), before=current, draft=stages,
               checked=[], final=digest(source), verdict=current)
    for trial in range(3):
        candidate = dict(source, code=prefix+code)
        replay = inspect_all(lib, engine, candidate, start)
        write_new(out / f'after-{trial}.json', replay)
        decision = assess(replay, candidate, recipe=recipe, before=current['metrics'])
        audit = replay['report'].get('micro') or {}
        item = dict(project=replay['project'], segments=replay['segments'],
                    peak_um=audit.get('peak_um'), **decision)
        log['checked'].append(item)
        print('COMPOUND', trial, item, replay['report']['unavailable'], flush=True)
        if decision['verdict'] in ('PROGRESS', 'SIM_QUALIFIED'):
            require(replay['segments'] > 1400000 and audit['safe'] and
                    replay['scope']['moves'] == replay['segments']-before['segments'],
                    'incomplete compound sweep')
            log.update(selected=trial, final=replay['project'], verdict=assess(replay, candidate))
            break
        if (trial == 2 or decision['reasons'] != ['MICRO_AUDIT']
                or audit.get('peak_um', 0) <= 1.25):
            break
        try:
            code, edits = feedback(code, start, audit['hot_lines_um'])
        except ValueError as exc:
            log['stop'] = str(exc)
            break
        write_new(out / f'feeds-{trial+1}.json', edits)
    write_new(out / 'decision.json', dict(log, checksum=digest(log)))
    return log


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--lib', type=Path, required=True)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--fine', action='store_true',
                        help='Generate an extra root pass from the independently replayed fine stock')
    args = parser.parse_args()
    raise SystemExit(0 if 'selected' in run(args.lib, args.out, fine=args.fine) else 1)
