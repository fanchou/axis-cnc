"""Shadow-only inverse tool design and iterative, full-stock verification."""
import argparse
from pathlib import Path

from .agent import GAP, MAX_SEGMENTS, checked_step
from .benchmark import source_for
from .candidates import assembly, require
from .evidence import assess
from .experiment import read, write_new
from .inverse import infer, SETBACK
from .proposals import mesh, propose
from .reach import obstruction
from .replay import Axis, digest, file_hash, inspect, isolated

SHADOW = Path(__file__).with_name('shadow')


def restore(lib, engine):
    """Regenerate the two previous shadow operations without importing a saved stock."""
    source = source_for(lib, 'impeller')
    target = read(SHADOW / 'results.json')
    require(digest(source) == target['seed'], 'unexpected embedded project')
    prior = read(SHADOW / 'trials.json')['trials']
    for label, expected in zip(('first', 'second'), prior, strict=True):
        recipe = read(SHADOW / (label + '.json'))
        result = isolated(lib, 'plan', 1200, source=source, recipe=recipe)
        require(result['engine'] == engine and 'code' in result['data'], 'missing warmup route')
        source = dict(source, code=result['data']['code'])
        require(digest(source) == expected['project'], 'shadow operation changed')
    require(digest(source) == target['project'], 'shadow parent mismatch')
    return source


def screen(axis, project, regions, coarse, fine, segments, tool, count, directory):
    setup = project['setup']
    require(setup['pitch'] == coarse['pitch'] > fine['pitch'] and
            regions['left_mm'] == setup['tolerance']['left_mm'], 'inventory evidence')
    traces, seeds = propose(mesh(project['geometry']), regions['spans'], tool['diameter'],
                            setup['pitch'], budget=64, reach=4, clearance=SETBACK)
    if not traces:
        return []
    solved = axis('solve_axis', curves=traces, tool=tool['id'], max_tilt=77,
                  gap=GAP, allowance=0, a_step=10)
    log = dict(seeds=seeds, covered=solved['covered'], blocked=solved['blocked'], batches=[])
    accepted = []
    paths = solved['paths']
    for index in range(0, len(paths), count):
        packet = paths[index:index+count]
        recipe = dict(op='route_plan', mode='simultaneous', tool=tool['id'], paths=packet,
                      feed=180, min_mm3=.00001, split=1)
        assembly(setup, recipe)
        axis('load', setup=setup, geometry=dict(project['geometry'], blank=coarse['blank']),
             code='G0 Z26\nG0 Z25\nM30\n')
        plan = axis('route_plan', options=[dict(tool=tool['id'], paths=packet)],
                    fine_blank=fine['blank'], feed=recipe['feed'], min_mm3=recipe['min_mm3'],
                    split=recipe['split'])
        route, = plan['options']
        row = dict(index=index, route=route, recipe=digest(recipe))
        log['batches'].append(row)
        if plan['selected'] != tool['id'] or route['reject'] or min(route['removed']) <= 0:
            row['rejected'] = 'NO_VALID_PATH'
            continue
        if route['segments'] + segments + 8 > MAX_SEGMENTS:
            row['rejected'] = 'MOVE_LIMIT'
            continue
        require(route['tool'] == tool['id'] and route['sweep']['passed'] is True
                and route['sweep']['blocked'] == 0 and route['sweep']['margin_mm'] == GAP
                and plan['code'].rstrip().endswith('\nM30'), 'invalid preview')
        write_new(directory / f'route-{index}.json', recipe)
        accepted.append((row, recipe, plan['code']))
    write_new(directory / 'screen.json', log)
    return sorted(accepted, key=lambda x: (-min(x[0]['route']['removed']), x[0]['route']['seconds']))


def run(lib, output):
    output.mkdir(parents=True, exist_ok=False)
    engine = file_hash(lib)
    source = restore(lib, engine)
    with Axis(lib) as axis:
        replay = inspect(axis, source)
        write_new(output / 'base.json', replay)
        require(assess(replay, source)['verdict'] == 'REST_REQUIRED' and not replay['custom'],
                'parent not eligible')
        registered, design = infer(axis, source, axis('rest_regions'))
        write_new(output / 'design.json', design)
    report = dict(engine=engine, parent=digest(source), rounds=[], stop='INCOMPLETE')
    step_size = 4
    while True:
        base = assess(replay, source)
        if base['verdict'] != 'REST_REQUIRED':
            report['stop'] = base['verdict']
            break
        with Axis(lib) as axis:
            job = axis('load', **registered)
            require(file_hash(lib) == engine and job['code'] == source['code']
                    and job['setup'] == registered['setup'] and job['segments'] == replay['segments'],
                    'changed stock or tool definition')
            regions = axis('rest_regions')
            require(regions['columns'] == base['metrics']['high']['base'], 'wrong starting stock')
            witness = obstruction(registered, regions)
            if report['rounds']:
                report['rounds'][-1]['obstruction'] = witness
            if len(report['rounds']) >= 2 and witness and report['rounds'][-2]['obstruction']:
                from .agent import confirm
                if confirm(report['rounds'][-2]['obstruction'], witness):
                    report['stop'] = 'TOOL_LIMIT'
                    break
            if replay['segments'] + 8 >= MAX_SEGMENTS or not regions['spans']:
                report['stop'] = 'MOVE_LIMIT' if regions['spans'] else 'NO_Z_TARGET'
                break
            directory = output / f"round-{len(report['rounds']) + 1:02d}"
            directory.mkdir()
            prefix = source['code'].rstrip().rsplit('\n', 1)[0] + '\n'
            start = axis('rest_scope')['end_line']
            require(prefix.count('\n') + 1 == start, 'unexpected end')
            coarse, fine = axis('rest_blank', fine=False), axis('rest_blank', fine=True)
            batch = screen(axis, registered, regions, coarse, fine, replay['segments'],
                           design['registered'], step_size, directory)
        step, project, result = checked_step(lib, engine, registered, base, prefix, start,
                                             batch, directory)
        step.update(stock=digest(regions), before=base['metrics'], batch_size=step_size)
        report['rounds'].append(step)
        write_new(directory / 'decision.json', step)
        print('EXTENSION', directory.name, step['selected'], step['verdict'], flush=True)
        if project is None:
            report['stop'] = step['verdict']
            report['obstruction'] = witness
            break
        source = registered = project
        replay = result
        step_size = max(1, step_size // 2)
    report.update(final=digest(source), verdict=assess(replay, source)['verdict'])
    write_new(output / 'decision.json', dict(report, checksum=digest(report)))
    print('RESULT', report['stop'], report['verdict'], report['final'], flush=True)
    return report


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--lib', type=Path, required=True)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    result = run(args.lib, args.out)
    raise SystemExit(0 if result['stop'] in ('TOOL_LIMIT', 'SIM_QUALIFIED') else 1)
