"""Replan the shadow suffix, then follow the measured, finite impeller creases."""
import argparse
import math
import re
from pathlib import Path

import numpy as np

from .agent import GAP, MAX_SEGMENTS
from .benchmark import TARGETS, source_for
from .candidates import assembly, require
from .evidence import assess
from .experiment import read, write_new
from .inverse import dimensions, local_contact, validate, SETBACK
from .proposals import mesh
from .reach import obstruction, unit
from .replay import Axis, NativeError, digest, file_hash, inspect, isolated
from .tool_search import SHADOW

DATA = Path(__file__).with_name('micro')


def packed_routes():
    # Group equal orientations of the two accepted T11 operations. This
    # changes the links, so we must plan and verify them all over again.
    a, b = [read(SHADOW / f'{name}.json') for name in ('first', 'second')]
    require(dict(a, paths=[]) == dict(b, paths=[]), 'different route parameters')
    paths = sorted(a['paths'] + b['paths'], key=lambda p: (p[0][4], p[0][3], p[0][0]))
    return [dict(a, paths=paths), *read(DATA / 'fallback.json')]


def restore(lib, engine):
    source = source_for(lib, 'impeller')
    require(digest(source) == TARGETS['impeller']['project'], 'unreviewed original')
    for i, recipe in enumerate(packed_routes()):
        if i == 1:
            setup = source['setup']
            t, = [t for t in setup['tools'] if t['id'] == 11]
            # Reconstruct the previously tested 0.4 mm / 1 degree fallback.
            tool = dict(t, id=recipe['tool'], taper=1.)
            source = dict(source, setup=dict(setup, tools=setup['tools'] + [tool]))
        result = isolated(lib, 'plan', 1200, source=source, recipe=recipe)
        require(result['engine'] == engine and 'code' in result['data'], 'invalid packed route')
        source = dict(source, code=result['data']['code'])
        print('REPLAN', i, digest(source), flush=True)
    return source


def witness(source, regions):
    # The certificate concerns only the pre-extension library. It is a
    # seed for the micro solver, never a claim of micro-tool infeasibility.
    original = [t for t in source['setup']['tools'] if t['profile'] != 'micro_ball']
    parent = dict(source, setup=dict(source['setup'], tools=original))
    return obstruction(parent, regions)


def design(axis, source, w):
    tools = source['setup']['tools']
    template = min((t for t in tools if t['profile'] == 'standard' and t['ball']
                    and t['taper'] > 0), key=lambda t: (t['diameter'], -t['taper']))
    d = dimensions(w, source['setup']['tolerance']['left_mm'], template)
    require(d['diameter_mm'] == .18 and d['half_taper_deg'] == 1.
            and d['flute_clears_plane'], 'outside supported micro envelope')
    available = set(range(1, 1 + source['setup']['drive']['pockets'])) - {t['id'] for t in tools}
    require(available, 'no free pocket')
    tool = dict(template, id=min(available), profile='micro_ball',
                diameter=float(np.float32(d['diameter_mm'])), taper=d['half_taper_deg'])
    contact = local_contact(mesh(source['geometry']), w, tool['diameter'])
    require(contact['tangent_on_faces'] and contact['radial_overlap_mm'] > 0, 'finite contact')
    project, reason = validate(axis, source, tool)
    require(project is not None, reason or 'rejected tool')
    return project, dict(tool=tool, dimensions=d, witness=w, contact=contact)


def crease(geometry, w, tool, setback=SETBACK):
    faces = mesh(geometry)[w['faces']]
    u, v = [x for x in faces[0] if (x == faces[1]).all(axis=1).any()]
    n, m = unit(np.cross(faces[:, 1]-faces[:, 0], faces[:, 2]-faces[:, 0]))
    require(-.99 < n @ m < 0 and abs(w['cosine'] - n @ m) < 1e-7, 'changed crease')
    radius = tool['diameter'] / 2
    offset = (radius + setback) * (n + m) / (1 + n @ m)
    normal = unit(n + m)
    count = 1 + math.ceil(np.linalg.norm(u-v)/tool['diameter'])
    return [[*(x + offset - radius*normal), *normal] for x in np.linspace(u, v, count)]


def poses(paths):
    # Equivalent spindle vectors have different rotary travel and fixtures.
    # A flipped representation has to pass native checks in its own right.
    yield paths
    other = [[[x, y, z, -a, c % 360 - 180] for x, y, z, a, c in p] for p in paths]
    if other != paths:
        yield other


def preview(axis, source, regions, blanks, segments, tool, w, setback=SETBACK):
    setup = source['setup']
    coarse, fine = blanks
    require(setup['pitch'] == coarse['pitch'] > fine['pitch']
            and setup['tolerance']['left_mm'] == regions['left_mm'], 'wrong inventory')
    axis('load', setup=setup, geometry=dict(source['geometry'], blank=coarse['blank']),
         code='G0 Z26\nG0 Z25\nM30\n')
    sol = axis('solve_axis', curves=[crease(source['geometry'], w, tool, setback)],
               tool=tool['id'], max_tilt=77, gap=GAP, allowance=0, a_step=5)
    log = dict(covered=sol['covered'], blocked=sol['blocked'], options=[], setback=setback)
    choices = []
    if sol['paths']:
        for index, paths in enumerate(poses(sol['paths'])):
            recipe = dict(tool=tool['id'], paths=paths, op='route_plan', mode='simultaneous',
                          feed=4, min_mm3=.00001, split=1)
            assembly(setup, recipe)
            plan = axis('route_plan', options=[dict(tool=tool['id'], paths=paths)],
                        fine_blank=fine['blank'], feed=recipe['feed'],
                        min_mm3=recipe['min_mm3'], split=recipe['split'])
            row, = plan['options']
            log['options'].append(row)
            if plan['selected'] != tool['id'] or row['reject'] or min(row['removed']) <= 0:
                continue
            require(row['sweep']['passed'] and row['sweep']['margin_mm'] == GAP
                    and row['sweep']['blocked'] == 0 and plan['code'].rstrip().endswith('\nM30'),
                    'invalid micro clearance')
            choices.append((index, recipe, plan['code']))
    # A standalone route includes the original tool change. When two T13
    # operations are consecutive the real program can be shorter. Ask the
    # unchanged native parser, never deduct a guessed number of segments.
    valid = []
    for index, recipe, code in choices:
        row = log['options'][index]
        prefix = source['code'].rstrip().rsplit('\n', 1)[0] + '\n'
        try:
            job = axis('load', **dict(source, code=prefix + code))
        except NativeError as exc:
            if '运动段' not in str(exc):
                raise
            row['reject'] = 'MOVE_LIMIT'
            continue
        require(segments < job['segments'] <= MAX_SEGMENTS and job['ended']
                and job['setup'] == setup and job['code'] == prefix + code, 'parsed suffix')
        row['linked_segments'] = job['segments']
        valid.append((index, recipe, code))
    valid.sort(key=lambda x: log['options'][x[0]]['linked_segments'])
    return log, valid


def exhausted(screen):
    return bool(screen['options']) and all(x['reject'] == 'MOVE_LIMIT'
                                          for x in screen['options'])



def retime(code, peak, reserve):
    """Only lower explicit modal F words of the freshly generated micro suffix."""
    require(0 < reserve < peak and math.isfinite(peak), 'invalid measured load')
    scale = .9 * reserve / peak

    def replace(match):
        value = math.floor(float(match[1])*scale*1000)/1000
        require(value >= .01, 'micro feed below controller minimum')
        return f'F{value:.3f}'

    changed, count = re.subn(r'(?<!\S)F([0-9]+(?:\.[0-9]+)?)(?=\s|$)', replace, code)
    require(count and changed != code, 'no feed adjustment')
    return changed


def remains(regions, point):
    x, y, z = point
    return any(i == x and j == y and lo <= z <= hi for i, j, lo, hi in regions['spans'])


def run(lib, out, rounds=8):
    require(1 <= rounds <= 8, 'search budget')
    out.mkdir(parents=True, exist_ok=False)
    engine = file_hash(lib)
    source = restore(lib, engine)
    original = source
    with Axis(lib) as axis:
        replay = inspect(axis, source)
    write_new(out / 'before.json', replay)
    base = assess(replay, source)
    reference = read(DATA / 'reference.json')
    require(base['verdict'] == 'REST_REQUIRED' and not replay['custom']
            and digest(source) == reference['packed_project']
            and base['metrics']['high'] == reference['metrics']['high']
            and all(x <= y + 1e-6 for k in ('missing', 'residual')
                    for x, y in zip(base['metrics'][k], reference['metrics'][k], strict=True)),
            'packed prefix changed earlier inspection')
    record = dict(engine=engine, packed=digest(source), segments=replay['segments'],
                  before=base, rounds=[], stop='BUDGET')
    print('PACKED', replay['segments'], base, flush=True)
    previous = None
    for index in range(rounds):
        require(file_hash(lib) == engine, 'changed engine')
        current = assess(replay, source)
        if current['verdict'] != 'REST_REQUIRED':
            record['stop'] = current['verdict']
            break
        with Axis(lib) as axis:
            job = axis('load', **source)
            require(job['segments'] == replay['segments'] and job['code'] == source['code']
                    and job['setup'] == source['setup'], 'changed project')
            regions = axis('rest_regions')
            require(regions['columns'] == current['metrics']['high']['base'], 'stale stock')
            if previous is not None:
                record['rounds'][-1]['witness_remains'] = remains(regions, previous['point'])
            w = witness(source, regions)
            if not w or (previous and previous['point'] == w['point']):
                record['stop'] = 'NO_NEW_WEDGE'
                break
            start = axis('rest_scope')['end_line']
            prefix = source['code'].rstrip().rsplit('\n', 1)[0] + '\n'
            require(prefix.count('\n')+1 == start, 'early termination')
            stocks = [axis('rest_blank', fine=fine) for fine in (False, True)]
            if not index:
                registered, design_log = design(axis, source, w)
                record['design'] = design_log
            else:
                registered = source
            tool = record['design']['tool']
            history = []
            for setback in (SETBACK, .0055, .0065):
                screen, choices = preview(axis, registered, regions, stocks, job['segments'],
                                          tool, w, setback)
                history.append(screen)
                feasible = []
                for candidate in choices:
                    index_id, _, code = candidate
                    axis('load', **dict(registered, code=code))
                    # Reserve 2 microns for load before the more expensive replay.
                    guard = axis('sweep_guard', from_line=1, margin_mm=GAP+.002)
                    screen['options'][index_id]['reserve'] = guard
                    if guard['passed'] and not guard['blocked']:
                        feasible.append(candidate)
                choices = feasible
                if choices or exhausted(screen):
                    break
        directory = out / f'round-{index+1:02d}'
        directory.mkdir()
        write_new(directory / 'screen.json', history)
        step = dict(parent=digest(source), stock=digest(regions), witness=w, checked=[])
        record['rounds'].append(step)
        if not choices:
            record['stop'] = ('MOVE_LIMIT' if exhausted(screen) else 'NO_SAFE_PREVIEW')
            break
        option, recipe, code = choices[0]
        write_new(directory / 'recipe.json', recipe)
        step['option'] = option
        accepted = False
        for trial in range(3):
            project = dict(registered, code=prefix + code)
            require(project['geometry'] == original['geometry']
                    and project['setup']['tolerance'] == original['setup']['tolerance']
                    and dict(project['setup'], tools=project['setup']['tools'][:-1])
                    == original['setup'], 'unexpected setup change')
            raw = isolated(lib, 'inspect', 1200, source=project, start=start)
            require(raw['engine'] == engine, 'engine mismatch')
            result = raw['data']
            write_new(directory / f'after-{trial}.json', result)
            decision = assess(result, project, before=current['metrics'], recipe=recipe)
            micro = result['report'].get('micro', {})
            step['checked'].append(dict(project=digest(project), segments=result['segments'],
                                        peak_um=micro.get('peak_um'), **decision))
            print('MICRO', index+1, trial, step['checked'][-1], flush=True)
            if decision['verdict'] in ('PROGRESS', 'SIM_QUALIFIED'):
                require(result['segments'] <= MAX_SEGMENTS and micro['safe'], 'invalid acceptance')
                step['selected'] = trial
                source, replay, previous = project, result, w
                accepted = True
                break
            if decision['reasons'] != ['MICRO_AUDIT'] or micro.get('peak_um', 0) <= 1.25:
                break
            try:
                code = retime(code, micro['peak_um'], 1.25)
            except ValueError:
                break
        if not accepted:
            record['stop'] = decision['verdict']
            break
        if decision['verdict'] == 'SIM_QUALIFIED':
            record['stop'] = decision['verdict']
            break
    if previous and 'selected' in record['rounds'][-1]:
        with Axis(lib) as axis:
            axis('load', **source)
            record['rounds'][-1]['witness_remains'] = remains(axis('rest_regions'), previous['point'])
    record.update(final=digest(source), verdict=assess(replay, source),
                  final_segments=replay['segments'])
    write_new(out / 'decision.json', dict(record, checksum=digest(record)))
    print('RESULT', record['stop'], record['final_segments'], record['verdict'], flush=True)
    return record


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--lib', type=Path, required=True)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--rounds', type=int, default=8)
    args = parser.parse_args()
    result = run(args.lib, args.out, args.rounds)
    raise SystemExit(0 if result['final'] != result['packed'] and result['stop'] not in
                     ('INCOMPLETE', 'BLOCKED') else 1)
