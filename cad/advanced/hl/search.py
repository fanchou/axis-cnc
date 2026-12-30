"""Replay the two local repair searches. Output is diagnostic and never installs NC."""
import argparse
from pathlib import Path

from .benchmark import GOLDEN, TARGETS, source_for
from .candidates import require
from .geometry_search import (both, curves, hub_wall, inner_wall, replicate, retract,
                              root_curves, rootpaths, strips)
from .repair import feedback, best
from .replay import Axis, digest, encode, isolated


def route(paths, tool=11, feed=260, split=1, minimum=.00002):
    return dict(op='route_plan', tool=tool, mode='simultaneous',
                paths=[[list(map(float, pose)) for pose in path] for path in paths],
                feed=feed, min_mm3=minimum, split=split)


def blade_routes(lib, parent, allowance, include_hub):
    with Axis(lib) as axis:
        axis('load', setup=parent['setup'], geometry=parent['geometry'], code='G0 Z26\nG0 Z25\nM30\n')
        solved = axis('solve_axis', tool=11, gap=.002, allowance=0, max_tilt=77,
                      a_step=7, curves=curves(parent['geometry'], delta=allowance))
    if include_hub:
        paths = replicate(root_curves() + hub_wall() + solved['paths'])
        return route(sorted(paths, key=lambda p: p[0][-1]))
    return route(replicate(solved['paths']), minimum=.0002)


def run(lib, key, directory):
    parent = source_for(lib, key, parent=True)
    require(digest(parent) == GOLDEN['cases'][key]['project'], 'wrong starting project')
    directory.mkdir(parents=True, exist_ok=False)
    original = isolated(lib, 'inspect', 1200, source=parent)
    engine, baseline = original['engine'], original['data']
    (directory / 'parent.json').write_bytes(encode(original))
    trials = []

    def trial(name, start, recipe=None):
        project = start
        if recipe:
            planned = isolated(lib, 'plan', 1200, source=start, recipe=recipe)
            require(planned['engine'] == engine and 'code' in planned['data'], 'no verified route')
            project = dict(start, code=planned['data']['code'])
        result = isolated(lib, 'inspect', 1200, source=project)
        require(result['engine'] == engine, 'mixed engines')
        row = feedback(parent, baseline, project, result['data'], name)
        if recipe:
            row['route'] = planned['data']['detail']
        trials.append(row)
        (directory / f'{name}.json').write_bytes(encode(result))
        (directory / 'trials.json').write_bytes(encode(trials))
        print(name, row['verdict'], row['metrics'].get('high'), flush=True)
        return project, row

    if key == 'yoke':
        setup = parent['setup']
        tool, = TARGETS[key]['added_tools']
        stock = dict(parent, setup=dict(setup, tools=setup['tools'] + [tool]))
        root = rootpaths(ball=False)
        _, first = trial('y2', stock, route(root + strips(), 12, 75, 0, .000001))
        if first['verdict'] == 'PROGRESS' and first['metrics']['high']['adaptive']:
            _, mirrored = trial('y3', stock, route(root + both(), 12, 75, 0, .000001))
            if mirrored['verdict'] == 'SIM_QUALIFIED':
                trial('fast', stock, route(root + both(), 12, 650, 0, .000001))
    else:
        fixed, check = trial('fix', dict(parent, code=retract(parent['code'])))
        # The T9 repair must remove the old sweep failure before planning any new pass.
        require(check['reasons'] == ['normal_UNRESOLVED'], 'unexpected T9 replay')
        _, seam = trial('seam', fixed, blade_routes(lib, fixed, .011, False))
        if seam['verdict'] == 'PROGRESS' and seam['metrics']['high']['normal']:
            combo, row = trial('combo', fixed, blade_routes(lib, fixed, .0055, True))
            if row['verdict'] == 'PROGRESS' and row['metrics']['high']['base']:
                with Axis(lib) as axis:
                    axis('load', **combo)
                    spans = axis('rest_regions')['spans']
                # Only explore the planar wall when an actual residual spans its radius.
                if any(18.55**2 <= x*x + y*y <= 18.8**2 and hi - lo > 1
                       for x, y, lo, hi in spans):
                    paths = sorted(replicate(inner_wall()), key=lambda p: p[0][-1])
                    trial('cw', combo, route(paths, split=2, minimum=.00001))
    winner = best(trials)
    require(winner is not None, 'no improvement')
    print('Selected', winner['label'], winner['verdict'], winner['project'])
    require(winner['project'] == TARGETS[key]['project'], 'different result, review required')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--lib', required=True, type=Path)
    parser.add_argument('--out', required=True, type=Path)
    parser.add_argument('key', choices=['impeller', 'yoke'])
    args = parser.parse_args()
    run(args.lib, args.key, args.out)
