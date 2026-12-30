"""Continue a reviewed root trial using three stock resolutions and whole-part feedback."""
import argparse
from pathlib import Path

import numpy as np

from .candidates import require
from .evidence import assess
from .experiment import read, write_new
from .proposals import mesh, station
from .replay import Axis, digest, file_hash, isolated
from .root_batch import (RESERVE, SEED, feedback, inspect_all, inventory, ordered,
                         replenish)
from .root_polish import patch_plan, propose_suffix, refined_regions


REFERENCE = Path(__file__).with_name('reports') / 'segmented-2026-12-30.json'


def without_end(source):
    prefix, end = source['code'].rstrip().rsplit('\n', 1)
    require(end == 'M30', 'unexpected terminal block')
    return prefix+'\n'


def restore_parent(lib, engine, seed, prior, out):
    """Prior artifacts supply recipes only. Never read a program or blank from them."""
    ref = read(REFERENCE)['refined_compound']
    parent = replenish(lib, engine, seed)
    require(digest(parent) == ref['seed'], 'changed prefix')
    prefix = without_end(parent)
    start = prefix.count('\n')+1
    if prior is not None and (prior/'decision.json').is_file():
        log = read(prior/'decision.json')
        check = log.pop('checksum')
        require(digest(log) == check == ref['decision_checksum'] and
                log['seed'] == ref['seed'] and log['final'] == ref['final'], 'prior result')
        for stage, expected in zip(log['draft'], ref['recipe_hashes'], strict=True):
            i = stage['stage']
            rec = read(prior/f'stage-{i:02d}.json')['recipe']
            require(digest(rec) == expected and digest(parent) == stage['parent'], 'stage binding')
            with Axis(lib) as axis:
                axis('load', **parent, segmented=True)
                stocks = [axis('rest_blank', fine=f) for f in (False, True)]
                recipe, row, code = patch_plan(axis, parent, stocks, seed['tool'],
                                               rec['paths'], rec['split'])
            require(recipe == rec and code and row['tally'] == stage['tally']
                    and row['removed'] == stage['removed'], 'changed root replay')
            parent = dict(parent, code=without_end(parent)+code)
            print('REBUILT', i, row['removed'], flush=True)
        require(digest(parent) == log['checked'][0]['project'], 'unbound draft')
        hot = read(prior/'after-0.json')['report']['micro']['hot_lines_um']
    else:
        # Deterministic cold path after the archived preview expires.
        folder = out/'rebuild'
        folder.mkdir()
        _, code, stages, _ = propose_suffix(lib, parent, seed['tool'], folder, fine=True)
        for stage, expected in zip(stages, ref['recipe_hashes'], strict=True):
            rec = read(folder / f"stage-{stage['stage']:02d}.json")['recipe']
            require(digest(rec) == expected, 'different regenerated recipe')
        parent = dict(parent, code=prefix+code)
        hot = inspect_all(lib, engine, parent, start)['report']['micro']['hot_lines_um']
    code, edits = feedback(parent['code'][len(prefix):], start, hot)
    parent = dict(parent, code=prefix+code)
    require([digest(edits)] == ref['feed_hashes'] and digest(parent) == ref['final'],
            'different reviewed parent')
    return parent, prefix, start


def unchanged(before, after, a, b):
    """A timing win is deliberately independent from geometric progress."""
    require(a['verdict'] == b['verdict'] and a['verdict'] in ('REST_REQUIRED', 'SIM_QUALIFIED')
            and not a['reasons'] and not b['reasons'], 'unsafe timing')
    require(after['total'] < before['total'] and before['segments'] == after['segments']
            and after['report']['refine']['total'] < before['report']['refine']['total'],
            'no time gain')
    for k in ('high', 'missing', 'residual'):
        require(a['metrics'][k] == b['metrics'][k], 'changed '+k)
    for k in ('scope', 'guard'):
        left, right = before[k], after[k]
        require({x: y for x, y in left.items() if x != 'end_line'} ==
                {x: y for x, y in right.items() if x != 'end_line'}, 'changed '+k)
    require(after['guard']['passed'] and not after['guard']['blocked'] and
            after['guard']['moves'] == after['scope']['moves'] > 0 and
            after['guard']['margin_mm'] == .002, 'incomplete sweep')
    v, w = before['report'], after['report']
    for x, y in ((v, w), (v['refine'], w['refine'])):
        require(x['execution'] == y['execution'], 'different motion or volume history')
    require(v['normal'] == w['normal'], 'changed surface measurements')
    for k in ('tiles', 'rays', 'step', 'outside', 'removed_mm3', 'residual_mm3', 'missing_mm3'):
        require(v['micro'][k] == w['micro'][k], 'different micro stock '+k)


def retime(lib, engine, parent, prefix, start, out):
    full = isolated(lib, 'inspect', 2700, source=parent, segmented=True, start=start,
                    air_from=start)
    before = full['data']
    require(full['engine'] == engine and not before['custom'], 'wrong timing input')
    proposal = before['report'].pop('air_plan')
    suffix = proposal.pop('suffix')
    write_new(out/'before.json', before)
    decision = assess(before, parent)
    require(decision['verdict'] == 'REST_REQUIRED' and
            proposal['moves'] == before['segments'] and proposal['accelerated'] > 0
            and parent['code'].startswith(prefix) and prefix.count('\n')+1 == start,
            'unverified timing prefix')
    timed = dict(parent, code=prefix+suffix)
    print('LINKS', proposal, digest(timed), flush=True)
    after = inspect_all(lib, engine, timed, start)
    write_new(out/'timed.json', after)
    require(after['total'] == proposal['seconds'], 'changed predicted timing')
    current = assess(after, timed)
    unchanged(before, after, decision, current)
    record = dict(engine=engine, parent=before['project'], before=decision,
                  plan=proposal, timed=after['project'], result=current)
    print('TIMING', current, flush=True)
    write_new(out/'timing.json', dict(record, checksum=digest(record)))
    return timed, after, current


def traces(tri, spans, excess, tool, iteration):
    """Trace near both sides of each measured point. Existing wall and floor
    faces participate in station projection, even at triangle boundaries."""
    radius = tool['diameter']/2
    offset = (.0065, .005, .008)[iteration]
    lo, hi = tri.min(axis=1), tri.max(axis=1)
    paths = []
    for probe in sorted(excess, key=lambda p: -p['signed_mm']):
        origin = np.asarray(probe['point'])
        normal = np.asarray(probe['normal'])
        require(origin.shape == normal.shape == (3,) and np.isfinite(origin).all()
                and abs(np.linalg.norm(normal)-1) < 1e-5, 'invalid probe')
        sample = origin+normal*min(radius, probe['signed_mm']*.75)
        bound = 6*radius
        patch = tri[np.all((lo <= sample+bound) & (hi >= sample-bound), axis=1)]
        if not len(patch):
            continue
        t = np.cross(normal, np.eye(3)[np.argmin(abs(normal))])
        t /= np.linalg.norm(t)
        for direction in (t, np.cross(normal, t)):
            strip = []
            for i in range(-3, 4):
                point = station(patch, sample+direction*radius*i, radius, offset)
                if point is None:
                    if i <= 0:
                        strip = []
                        if i == 0:
                            break
                        continue
                    break
                strip.append(point)
            if len(strip) >= 2:
                paths.append(strip)
    direct = len(paths)
    # Keep probe targets first. Spatially local batches make PCA useful at
    # thin isolated remnants which did not intersect a sampled coarse ray.
    from .proposals import propose
    for i in range(0, len(spans), 220):
        rows, _ = propose(tri, spans[i:i+220], tool['diameter'], radius,
                          budget=256, clearance=offset, cross=iteration == 1,
                          reach=(2., 1.25, 3.)[iteration])
        paths.extend(rows)
    return paths, direct


def plan_round(lib, source, replay, current, tool, iteration):
    with Axis(lib) as axis:
        prefix, start, coarse, stocks = inventory(axis, source, replay, current['metrics'])
        fine = refined_regions(axis, source, stocks[1])
        require(fine['columns'] == current['metrics']['high']['fine'], 'fine map mismatch')
        normal = replay['report']['normal']
        require(len(normal['excess']) == min(normal['high'], 512), 'missing excess positions')
        spans = coarse['spans'] + fine['spans']
        curves, direct = traces(mesh(source['geometry']), spans, normal['excess'], tool, iteration)
        info = dict(parent=digest(source), grids=[digest(coarse), digest(fine)],
                    probes=len(normal['excess']), direct=direct, curves=len(curves))
        if not curves:
            return prefix, start, info, None
        solved = axis('solve_axis', curves=curves, tool=tool['id'], max_tilt=75,
                      gap=RESERVE, allowance=0, a_step=(10, 7, 8)[iteration])
        require(solved['covered']+solved['blocked'] == sum(map(len, curves)),
                'incomplete axis coverage')
        paths = ordered(solved.pop('paths'))
        info.update(solve=solved)
        if not paths:
            return prefix, start, info, None
        recipe, row, code = patch_plan(axis, source, stocks, tool, paths, 1)
        info.update(recipe=recipe, preview=row)
        return prefix, start, info, code


def search(lib, engine, source, replay, current, tool, out, rounds):
    log = dict(engine=engine, initial=digest(source), rounds=[])
    for i in range(rounds):
        if current['verdict'] == 'SIM_QUALIFIED':
            break
        prefix, start, info, code = plan_round(lib, source, replay, current, tool, i)
        write_new(out/f'plan-{i}.json', info)
        row = info.get('preview', {})
        step = dict(parent=digest(source), plan=digest(info), checked=[],
                    tally=row.get('tally'), removed=row.get('removed'), reject=row.get('reject'))
        log['rounds'].append(step)
        print('PLAN', i, step, flush=True)
        if not code:
            continue
        for trial in range(3):
            candidate = dict(source, code=prefix+code)
            check = inspect_all(lib, engine, candidate, start)
            write_new(out/f'whole-{i}-{trial}.json', check)
            decision = assess(check, candidate, recipe=info['recipe'], before=current['metrics'])
            audit = check['report'].get('micro') or {}
            item = dict(project=check['project'], segments=check['segments'],
                        peak_um=audit.get('peak_um'), **decision)
            step['checked'].append(item)
            print('WHOLE', i, trial, item, flush=True)
            if decision['verdict'] in ('PROGRESS', 'SIM_QUALIFIED'):
                require(check['scope']['moves'] == check['segments']-replay['segments']
                        and audit['safe'] and candidate['code'].startswith(without_end(source)),
                        'incomplete trial')
                step['selected'] = trial
                source, replay, current = candidate, check, assess(check, candidate)
                break
            if trial == 2 or decision['reasons'] != ['MICRO_AUDIT']:
                break
            try:
                code, edits = feedback(code, start, audit['hot_lines_um'])
            except ValueError as exc:
                step['stop'] = str(exc)
                break
            write_new(out/f'feeds-{i}-{trial}.json', edits)
    log.update(final=digest(source), result=current)
    write_new(out/'decision.json', dict(log, checksum=digest(log)))
    return log


def run(lib, prior, out, rounds):
    out.mkdir(parents=True, exist_ok=False)
    engine, seed = file_hash(lib), read(SEED)
    parent, prefix, start = restore_parent(lib, engine, seed, prior, out)
    timed, replay, current = retime(lib, engine, parent, prefix, start, out)
    return search(lib, engine, timed, replay, current, seed['tool'], out, rounds)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--lib', type=Path, required=True)
    parser.add_argument('--prior', type=Path)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--rounds', type=int, choices=range(1, 4), default=2)
    print('FINAL', run(**vars(parser.parse_args()))['result'], flush=True)
