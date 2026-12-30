"""Try a joint finishing pass with longer probe traces and retime its complete micro suffix."""
import argparse
from pathlib import Path

import numpy as np

from .candidates import require
from .evidence import assess
from .experiment import read, write_new
from .hub_search import plan_round, restore_parent, traces, unchanged, without_end
from .proposals import mesh, station
from .replay import Axis, digest, file_hash, isolated
from .root_batch import RESERVE, SEED, feedback, inspect_all, ordered
from .root_polish import patch_plan, refined_regions


def fan(tri, records, tool):
    """Follow longer tangents out of an isolated high point, stopping at
    a gap in the local patch. Native dual-grid minimum gain still applies."""
    radius = tool['diameter']/2
    lo, hi = tri.min(axis=1), tri.max(axis=1)
    paths = []
    for probe in sorted(records, key=lambda r: -r['signed_mm'])[:32]:
        p = np.asarray(probe['point'])
        n = np.asarray(probe['normal'])
        require(p.shape == n.shape == (3,) and np.isfinite(p).all()
                and abs(np.linalg.norm(n)-1) < 1e-5, 'invalid fan probe')
        t = np.cross(n, np.eye(3)[np.argmin(abs(n))])
        t /= np.linalg.norm(t)
        b = np.cross(n, t)
        sample = p + n*min(.04, .8*probe['signed_mm'])
        patch = tri[np.all((lo <= sample+1.25) & (hi >= sample-1.25), axis=1)]
        if not len(patch):
            continue
        for angle in np.linspace(0, np.pi*2, 12, endpoint=False):
            direction = t*np.cos(angle) + b*np.sin(angle)
            line = []
            for i in range(11):
                point = station(patch, sample+direction*.085*i, radius, .005)
                if point is None:
                    break
                line.append(point)
            if len(line) >= 2:
                paths.append(line)
    return paths


def extend(lib, draft, probes, tool, iteration=1):
    """Only build a preview. No intermediate stock is eligible for acceptance."""
    require(iteration in (1, 2), 'unknown finishing strategy')
    with Axis(lib) as axis:
        job = axis('load', **draft, segmented=True)
        require(job['ended'] and not job['custom'] and job['code'] == draft['code']
                and job['setup'] == draft['setup'], 'invalid draft')
        coarse = axis('rest_regions')
        remaining = []
        if probes:
            offsets = axis('normal_probes', points=[q['point']+q['normal'] for q in probes])
            require(len(offsets) == len(probes) and None not in offsets, 'unresolved fan probes')
            remaining = [dict(q, signed_mm=d) for q, d in zip(probes, offsets, strict=True)
                         if d > draft['setup']['tolerance']['left_mm']]
        stocks = [axis('rest_blank', fine=f) for f in (False, True)]
        fine = refined_regions(axis, draft, stocks[1])
        tri = mesh(draft['geometry'])
        radial = fan(tri, remaining, tool)
        cross, _ = traces(tri, coarse['spans']+fine['spans'], remaining, tool, iteration)
        curves = radial+cross
        info = dict(parent=digest(draft), remaining=remaining, fan=len(radial), cross=len(cross),
                    grids=[digest(coarse), digest(fine)])
        if not curves:
            return info, None
        solved = axis('solve_axis', curves=curves, tool=tool['id'], max_tilt=75,
                      gap=RESERVE, allowance=0, a_step=7 if iteration == 1 else 8)
        require(solved['covered']+solved['blocked'] == sum(map(len, curves)), 'axis coverage')
        paths = ordered(solved.pop('paths'))
        info.update(solve=solved)
        if not paths:
            return info, None
        rec, row, code = patch_plan(axis, draft, stocks, tool, paths, 1)
        info.update(recipe=rec, preview=row)
        return info, code


def check_scope(replay, previous, tool):
    # This scope includes all the old T13 moves whose air feed might change.
    require(replay['scope']['moves']-previous['scope']['moves'] ==
            replay['segments']-previous['segments'] > 0 and
            replay['scope']['tools'] == previous['scope']['tools'] == [tool['id']],
            'partial micro suffix')


def run(lib, prior, out, long_pass=False):
    out.mkdir(parents=True, exist_ok=False)
    engine, seed = file_hash(lib), read(SEED)
    tool = seed['tool']
    parent, original, first = restore_parent(lib, engine, seed, prior, out)
    before = inspect_all(lib, engine, parent, first)
    write_new(out/'before.json', before)
    current = assess(before, parent)
    require(current['verdict'] == 'REST_REQUIRED', 'parent gate')
    prefix, start, plan, code = plan_round(lib, parent, before, current, tool, 0)
    write_new(out/'plan-0.json', plan)
    require(code and prefix.startswith(original), 'no first candidate')
    draft = dict(parent, code=prefix+code)
    plans = [digest(plan)]
    for index in range(1, 3 if long_pass else 2):
        extra, more = extend(lib, draft, before['report']['normal']['excess'], tool, index)
        write_new(out/f'plan-{index}.json', extra)
        plans.append(digest(extra))
        row = extra.get('preview', {})
        print('COMBINED', index, extra['fan'], extra['cross'], row.get('tally'),
              row.get('removed'), row.get('reject'), flush=True)
        if more:
            draft = dict(parent, code=without_end(draft)+more)
    code = draft['code'][len(prefix):]
    log = dict(engine=engine, parent=digest(parent), plans=plans,
               checked=[], final=digest(parent), result=current)
    for trial in range(3):
        candidate = dict(parent, code=prefix+code)
        proposal = None
        if trial == 0:
            check = inspect_all(lib, engine, candidate, first)
        else:
            try:
                full = isolated(lib, 'inspect', 2700, source=candidate,
                                segmented=True, start=first, air_from=first)
                check = full['data']
                require(engine == full['engine'] and not check['custom'], 'wrong timing engine')
                proposal = check['report'].pop('air_plan')
            except RuntimeError as exc:
                # A rejected timing request cannot replace inspection evidence.
                print('NO LINK PLAN', str(exc)[-256:], flush=True)
                check = inspect_all(lib, engine, candidate, first)
        write_new(out/f'whole-{trial}.json', check)
        decision = assess(check, candidate, recipe=plan['recipe'], before=current['metrics'])
        audit = check['report'].get('micro') or {}
        item = dict(project=check['project'], segments=check['segments'],
                    peak_um=audit.get('peak_um'), **decision)
        log['checked'].append(item)
        print('WHOLE', trial, item, flush=True)
        if decision['verdict'] in ('PROGRESS', 'SIM_QUALIFIED'):
            check_scope(check, before, tool)
            log.update(selected=trial, final=digest(candidate), result=assess(check, candidate))
            if proposal and proposal['accelerated']:
                timed = dict(candidate, code=original+proposal.pop('suffix'))
                after = inspect_all(lib, engine, timed, first)
                write_new(out/'timed.json', after)
                final = assess(after, timed, recipe=plan['recipe'], before=current['metrics'])
                require(after['total'] == proposal['seconds'] and
                        proposal['moves'] == after['segments'] and
                        final['verdict'] == decision['verdict'], 'timed candidate changed')
                check_scope(after, before, tool)
                reviewed = assess(after, timed)
                unchanged(check, after, log['result'], reviewed)
                log.update(links=proposal, final=digest(timed), result=reviewed)
            break
        if trial == 2 or decision['reasons'] != ['MICRO_AUDIT']:
            break
        try:
            code, edits = feedback(code, start, audit['hot_lines_um'])
        except ValueError as exc:
            log['stop'] = str(exc)
            break
        write_new(out/f'feeds-{trial+1}.json', edits)
    write_new(out/'decision.json', dict(log, checksum=digest(log)))
    return log


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--lib', type=Path, required=True)
    parser.add_argument('--prior', type=Path)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--long-pass', action='store_true',
                        help='Recompute both stocks and also try longer principal traces')
    print('FINAL', run(**vars(parser.parse_args()))['result'], flush=True)
