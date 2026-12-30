"""Generate finite blade-root passes from the current out-of-band spans."""
import argparse
from pathlib import Path
import re
import math

import numpy as np

from .candidates import assembly, require
from .evidence import assess
from .experiment import read, write_new
from .micro_search import restore
from .proposals import mesh
from .replay import Axis, digest, file_hash, isolated
from .reach import unit


def corners(tri):
    n = unit(np.cross(tri[:, 1]-tri[:, 0], tri[:, 2]-tri[:, 0]))
    edges = {}
    for k in np.flatnonzero(n[:, 2] > 1-1e-10):
        for j in range(3):
            edges[tuple(tri[k, j]), tuple(tri[k, j-1])] = int(k)
    for i in np.flatnonzero((n[:, 2] < .45) & (n[:, 2] > -.95)):
        for j in range(3):
            p, q = tri[i, j-1], tri[i, j]
            k = edges.get((tuple(p), tuple(q)))
            if k is None:
                continue
            u, v = n[k], n[i]
            if (tri[i]-p).dot(u).max() < 1e-6 or (tri[k]-p).dot(v).max() < 1e-6:
                continue
            if np.linalg.norm(p-q) >= .015:
                yield (k, int(i)), p, q, u, v


def floor_lanes(tri, regions, tool, setback=.0065):
    """Group root-adjacent floor remnants into short parallel strips on the parent edge."""
    if not regions['spans']:
        return []
    spans = np.asarray(regions['spans'], dtype=float)
    require(spans.ndim == 2 and spans.shape[1] == 4 and np.isfinite(spans).all()
            and np.all(spans[:, 3] > spans[:, 2]), 'invalid floor residuals')
    radius = tool['diameter']/2
    strips = []
    # Assign at most one edge to each span, including near a mesh seam.
    owner = {}
    for faces, p, q, u, v in corners(tri):
        length = np.linalg.norm(q-p)
        d = unit(q-p)
        side = unit(v-u*(v@u))
        local = spans[:, :3]-p
        z, along, width = local@u, local@d, local@side
        valid = np.flatnonzero((z >= 0) & (z < radius) & (width > 0)
                               & (width <= radius*12) & (along >= -radius)
                               & (along <= length+radius))
        for j in valid:
            key = (float(width[j]**2 + (along[j]-np.clip(along[j], 0, length))**2), faces)
            if j not in owner or key < owner[j][0]:
                owner[j] = (key, p, u, v, d, side, width[j], along[j], length)
    grouped = {}
    for j, ((_, faces), p, u, v, d, side, width, along, length) in owner.items():
        band = int(width / radius)
        row = grouped.setdefault((faces, band), [p, u, v, d, side, length, [], [], []])
        row[6].append(width)
        row[7].append(along)
        row[8].append(j)
    for (faces, band), (p, u, v, d, side, length, widths, along, ids) in grouped.items():
        # The tool centre must clear both faces even if a span lies nearer
        # the wall. Leave the actual shell, shank and stock checks to AXIS.
        h = radius+setback
        w = max(h*(1-u@v)/(side@v), (min(widths)+max(widths))*.5)
        origin = p+h*u+w*side
        lo, hi = max(0., min(along)-radius), min(length, max(along)+radius)
        if hi-lo < .015:
            continue
        xyz = spans[ids, :3].copy()
        xyz[:, 2] = np.clip(origin[2], spans[ids, 2], spans[ids, 3])
        nearest = origin + np.clip(along, lo, hi)[:, None]*d
        hit = np.linalg.norm(xyz-nearest, axis=1) < radius-.0005
        if not hit.any():
            continue
        score = float((spans[ids, 3]-spans[ids, 2])[hit].sum())
        direction = unit(u+v)
        points = origin + np.linspace(lo, hi, max(2, math.ceil((hi-lo)/.36)+1))[:, None]*d
        strips.append(dict(faces=list(faces), band=band, hits=int(hit.sum()), score=score,
                           cosine=float(u@v), curve=[[*x-radius*direction, *direction] for x in points]))
    return sorted(strips, key=lambda r: (-r['score'], r['faces'], r['band']))


def ridges(tri, regions, tool, setback=.0065):
    """Rank candidate edge sweeps by distinct residual columns within the moving ball."""
    if not regions['spans']:
        return []
    spans = np.array(regions['spans'], dtype=float)
    require(spans.ndim == 2 and spans.shape[1] == 4 and np.isfinite(spans).all()
            and np.all(spans[:, 3] > spans[:, 2]), 'invalid root residuals')
    radius = tool['diameter']/2
    roots = []
    for faces, p, q, u, v in corners(tri):
        # Axis solver accepts a virtual contact and normal. The tangent
        # centre is offset from BOTH finite faces, not the mesh vertex.
        direction = unit(u+v)
        offset = (radius+setback)*(u+v)/(1+u@v)
        start, end = p+offset, q+offset
        length = np.linalg.norm(end-start)
        if length < .015:
            continue
        d = (end-start)/length
        xyz = spans[:, :3].copy()
        xyz[:, 2] = np.clip(start[2], spans[:, 2], spans[:, 3])
        along = np.clip((xyz-start)@d, 0, length)
        gap = np.linalg.norm(xyz-start-along[:, None]*d, axis=1)
        indices = np.flatnonzero(gap < radius-.0005)
        if not len(indices):
            continue
        reach = np.sqrt(np.maximum(0, radius**2 - np.sum(
            (xyz[indices, :2]-start[:2]-along[indices, None]*d[:2])**2, axis=1)))
        cut = np.minimum(spans[indices, 3], start[2]+reach) - np.maximum(
            spans[indices, 2], start[2]-reach)
        score = float(np.maximum(cut, 0.).sum())
        if score <= 0:
            continue
        points = np.linspace(start, end, max(2, math.ceil(length/.36)+1))
        roots.append(dict(faces=list(faces), score=score, hits=len(indices),
                          center=((start+end)*.5).tolist(), cosine=float(u@v),
                          curve=[[*x-radius*direction,*direction] for x in points]))
    return sorted(roots, key=lambda r: (-r['score'], r['faces']))


def direct(root, tool, tilt_extra=2., azimuth=0.):
    """Start just past the inclined face plus half taper. All poses need native clearance."""
    r = tool['diameter']/2
    normal = np.array(root['curve'][0][3:])
    angle = math.degrees(math.asin(-root['cosine'])) + tool['taper'] + tilt_extra
    tilt = max(0., math.ceil(angle))
    c = math.degrees(math.atan2(normal[0], normal[1])) + azimuth if tilt else 0.
    c = (c + 180) % 360 - 180
    if abs(c) > 90:
        tilt = -tilt
        c -= math.copysign(180, c)
    a, b = map(math.radians, (tilt, c))
    axis = np.array([math.sin(a)*math.sin(b), math.sin(a)*math.cos(b), math.cos(a)])
    return [[*(np.array(row[:3]) + r*(normal-axis)).tolist(), tilt, c] for row in root['curve']]


def ordered(paths):
    return sorted(paths, key=lambda p: (p[0][3] < 0, p[0][4] * (1 if p[0][3] >= 0 else -1)))


SEED = Path(__file__).with_name('batch') / 'seed.json'
RESERVE = .004
FEED = re.compile(r'(?<!\S)F([0-9]+(?:\.[0-9]+)?)(?=\s|$)')


def replenish(lib, engine, seed):
    """Reproduce the reviewed T11/T12/T13 prefix without trusting a saved IPW."""
    source = restore(lib, engine)
    require(digest(source) == seed['packed'], 'packed prefix changed')
    setup = source['setup']
    source = dict(source, setup=dict(setup, tools=setup['tools']+[seed['tool']]))
    for step in seed['steps']:
        planned = isolated(lib, 'plan', 1200, source=source, recipe=step['recipe'])
        require(planned['engine'] == engine, 'changed planner')
        source = dict(source, code=planned['data']['code'])
        require(digest(source) == step['project'], 'different micro prefix')
        print('RESTORE', step['project'], flush=True)
    return source


def feedback(code, start, measured):
    """Only touch new loaded feed lines, using the worst fine interpolation per NC line."""
    rows = code.splitlines(keepends=True)
    modal = None
    edits = {}
    hot = {int(i)-start: um for i, um in measured.items() if int(i) >= start}
    require(hot and min(hot) >= 0 and max(hot) < len(rows), 'missing line feedback')
    reset = False
    for i, row in enumerate(rows):
        match = FEED.search(row)
        if match:
            modal = float(match[1])
            reset = False
        if 'G1' not in row.split():
            require(i not in hot, 'unexpected loaded motion')
            continue
        require(modal is not None and modal >= .01, 'unknown feed')
        if i in hot:
            peak = hot[i]
            require(math.isfinite(peak) and peak > 1.25, 'invalid line load')
            new = max(.01, math.floor(1000*modal*1.1/peak)/1000)
            require(new < modal, 'controller feed exhausted')
            rows[i] = f'F{new:.3f} ' + FEED.sub('', row).lstrip()
            edits[str(i+start)] = [modal, new]
            reset = True
        elif reset:
            # A lowered F must not leak into a later modal block.
            rows[i] = f'F{modal:g} ' + row
            reset = False
    require(len(edits) == len(hot), 'line coverage')
    return ''.join(rows), edits


def inventory(axis, source, replay, metrics):
    job = axis('load', **source, segmented=True)
    require(job['code'] == source['code'] and job['setup'] == source['setup']
            and not job['custom'] and job['ended'] and job['segments'] == replay['segments']
            and digest(source) == replay['project'], 'parent stock mismatch')
    regions = axis('rest_regions')
    start = axis('rest_scope')['end_line']
    prefix, last = source['code'].rstrip().rsplit('\n', 1)
    require(last == 'M30' and prefix.count('\n')+2 == start, 'early termination')
    require(regions['columns'] == metrics['high']['base'] and
            regions['left_mm'] == source['setup']['tolerance']['left_mm'], 'wrong residual map')
    stocks = [axis('rest_blank', fine=fine) for fine in (False, True)]
    v = replay['report']
    for view, stock, pitch in zip((v, v['refine']), stocks,
                                  (source['setup']['pitch'], v['refine']['fine']), strict=True):
        require(stock['pitch'] == pitch and
                abs(stock['removed'] - view['execution']['removed']) <= 1e-6, 'stale IPW')
    return prefix+'\n', start, regions, stocks


def preview(axis, source, stocks, tool, roots, extra):
    setup = source['setup']
    coarse, fine = stocks
    axis('load', setup=setup, code='G0 Z26\nG0 Z25\nM30\n',
         geometry=dict(source['geometry'], blank=coarse['blank']))
    paths = ordered([direct(row, tool, tilt_extra=extra) for row in roots])
    recipe = dict(op='route_plan', mode='simultaneous', tool=tool['id'],
                  paths=paths, feed=4, min_mm3=.00001, split=0)
    require(assembly(setup, recipe) == tool, 'unexpected assembly')
    plan = axis('route_plan', options=[dict(tool=tool['id'], paths=paths)],
                fine_blank=fine['blank'], reserve_mm=RESERVE,
                **{k: recipe[k] for k in ('feed', 'min_mm3', 'split')})
    row, = plan['options']
    require(row['tool'] == tool['id'], 'route tool mismatch')
    if plan['selected'] is None:
        return recipe, row, None
    require(plan['selected'] == tool['id'] and not row['reject'] and row['tally']['accepted']
            and len(row['removed']) == 2 and min(row['removed']) > 0
            and row['sweep']['passed'] and not row['sweep']['blocked']
            and row['sweep']['margin_mm'] == RESERVE and plan['code'].rstrip().endswith('\nM30'),
            'invalid batch preview')
    return recipe, row, plan['code']


def inspect_all(lib, engine, source, start=None):
    result = isolated(lib, 'inspect', 2700, source=source, start=start, segmented=True)
    require(result['engine'] == engine and not result['data']['custom'], 'not original stock')
    return result['data']


def run(lib, out, rounds=5, batch=768):
    require(1 <= rounds <= 8 and 1 <= batch <= 768, 'invalid search budget')
    out.mkdir(parents=True, exist_ok=False)
    engine = file_hash(lib)
    seed = read(SEED)
    source = replenish(lib, engine, seed)
    replay = inspect_all(lib, engine, source)
    write_new(out / 'before.json', replay)
    current = assess(replay, source)
    print('SEED', replay['segments'], current, flush=True)
    require(current['verdict'] == 'REST_REQUIRED' and replay['segments'] == seed['segments']
            and current['metrics']['high'] == seed['metrics']['high']
            and abs(current['metrics']['cycle_s']-seed['metrics']['cycle_s']) < .001
            and all(abs(x-y) <= 1e-6 for k in ('missing', 'residual')
                    for x, y in zip(current['metrics'][k], seed['metrics'][k], strict=True)),
            'segmentation changed reference')
    return search(lib, engine, out, source, replay, seed['tool'], rounds, batch)


def search(lib, engine, out, source, replay, tool, rounds, batch):
    record = dict(engine=engine, seed=digest(source), segments=replay['segments'],
                  before=assess(replay, source), rounds=[], stop='BUDGET')
    tri = mesh(source['geometry'])
    tried = set()
    # Follow the actual residual map outward from the intersection.
    strategies = [(ridges, .0065, 2.), (floor_lanes, .0065, 2.),
                  (ridges, .0045, 1.), (floor_lanes, .0055, 3.)]

    def key(row, setback):
        return (setback, *row['faces'], row.get('band'))

    for i in range(rounds):
        current = assess(replay, source)
        require(current['verdict'] == 'REST_REQUIRED' and file_hash(lib) == engine, 'bad parent')
        with Axis(lib) as axis:
            prefix, start, regions, stocks = inventory(axis, source, replay, current['metrics'])
            for propose, setback, extra in strategies:
                roots = [r for r in propose(tri, regions, tool, setback)
                         if key(r, setback) not in tried]
                if roots:
                    break
            if not roots:
                record['stop'] = 'NO_NEW_ROOTS'
                break
            chosen = roots[:min(batch, 240) if not i else batch]
            tried.update(key(r, setback) for r in chosen)
            recipe, row, code = preview(axis, source, stocks, tool, chosen, extra)
        folder = out / f'round-{i+1:02d}'
        folder.mkdir()
        write_new(folder / 'recipe.json', recipe)
        write_new(folder / 'preview.json', row)
        step = dict(parent=digest(source), stock=digest(regions), available=len(roots),
                    family=propose.__name__, setback=setback, tilt_extra=extra, proposed=len(chosen), tally=row['tally'],
                    preview=row['removed'], checked=[])
        record['rounds'].append(step)
        print('ROOTS', i+1, step, flush=True)
        if not code:
            step['reject'] = row['reject'] or 'NO_SAFE_PATH'
            continue
        for trial in range(3):
            project = dict(source, code=prefix+code)
            result = inspect_all(lib, engine, project, start)
            write_new(folder / f'after-{trial}.json', result)
            decision = assess(result, project, recipe=recipe, before=current['metrics'])
            audit = result['report'].get('micro') or {}
            item = dict(project=digest(project), segments=result['segments'],
                        peak_um=audit.get('peak_um'), **decision)
            step['checked'].append(item)
            print('VERIFY', i+1, trial, item, result['report']['unavailable'], flush=True)
            if decision['verdict'] in ('PROGRESS', 'SIM_QUALIFIED'):
                require(result['segments'] > replay['segments'] and audit['safe'] and
                        result['scope']['moves'] == result['segments']-replay['segments'],
                        'incomplete suffix')
                source, replay = project, result
                step['selected'] = trial
                break
            if (trial == 2 or decision['reasons'] != ['MICRO_AUDIT']
                    or audit.get('peak_um', 0) <= 1.25):
                break
            try:
                code, edits = feedback(code, start, audit['hot_lines_um'])
                write_new(folder / f'feeds-{trial+1}.json', edits)
            except ValueError as exc:
                step['reject'] = str(exc)
                break
        if decision['verdict'] in ('SIM_QUALIFIED', 'INCOMPLETE'):
            record['stop'] = decision['verdict']
            break
    record.update(final=digest(source), verdict=assess(replay, source),
                  final_segments=replay['segments'])
    write_new(out / 'decision.json', dict(record, checksum=digest(record)))
    print('RESULT', record['stop'], record['final_segments'], record['verdict'], flush=True)
    return record


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--lib', type=Path, required=True)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--rounds', type=int, default=5)
    parser.add_argument('--batch', type=int, default=768)
    args = parser.parse_args()
    result = run(args.lib, args.out, args.rounds, args.batch)
    raise SystemExit(0 if result['final_segments'] > 1400000 and result['final'] != result['seed']
                     and result['stop'] != 'INCOMPLETE' else 1)
