"""Trusted host recipes. The learned policy only permutes their opaque IDs."""
import math

from .replay import NativeError, digest

DIMENSIONS = ('diameter', 'flute', 'length', 'holder')
REST = {'step', 'depth', 'feed', 'rpm', 'angle', 'c', 'directions'}
ROUTE = {'paths', 'feed', 'min_mm3', 'split'}
COMMON = {'op', 'tool', 'mode'}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def number(value, lo, hi):
    return type(value) in (int, float) and math.isfinite(value) and lo <= value <= hi


def assembly(setup, recipe):
    op, mode, tid = recipe['op'], recipe['mode'], recipe['tool']
    require(op in ('rest_auto', 'route_plan'), 'unknown planner')
    require(mode in ('fixed', 'indexed', 'simultaneous'), 'axis permission')
    require(set(recipe) == COMMON | (REST if op == 'rest_auto' else ROUTE), 'recipe fields')
    tools = [t for t in setup['tools'] if t['id'] == tid]
    require(type(tid) is int and len(tools) == 1, 'tool not registered')
    t = tools[0]
    if t['profile'] == 'micro_ball':
        require(op == 'route_plan' and t['ball'] is True and t['teeth'] == 2
                and number(t['diameter'], .18, .18000001) and t['taper'] == 1
                and (t['flute'], t['length'], t['shank'], t['holder']) == (36, 41, 5, 18)
                and t['tip'] == t['corner'] == t['angle'] == 0 and setup['pitch'] <= .25,
                'unsupported micro assembly')
    else:
        require(t['profile'] == 'standard' and number(t['taper'], 0, 30), 'unsupported tool profile')
    if op == 'rest_auto':
        require(mode != 'simultaneous' and t['ball'] and t['taper'] == 0, 'indexed ball tool required')
        matches = [x for x in setup['tools'] if x['ball'] and
                   all(t[k] == x[k] for k in DIMENSIONS)]
        require(len(matches) == 1, 'ambiguous assembly')
        require(number(recipe['angle'], -35, 35) and number(recipe['c'], -360, 360)
                and number(recipe['step'], .08, t['diameter'] / 2)
                and number(recipe['depth'], .05, t['diameter'] / 2)
                and number(recipe['rpm'], 1, 40000) and number(recipe['feed'], 1, 30000),
                'invalid rest parameters')
        ids = recipe['directions']
        require(isinstance(ids, list) and 1 <= len(ids) <= 6 and
                all(type(i) is int and i in range(6) for i in ids) and
                len(ids) == len(set(ids)), 'direction indices')
        if mode == 'fixed':
            require(recipe['angle'] == recipe['c'] == 0 and ids == [0], 'nonvertical rest')
    else:
        require(mode != 'indexed', 'route requires fixed or simultaneous permission')
        require(type(recipe['split']) is int and recipe['split'] in range(5)
                and type(recipe['feed']) is int and 1 <= recipe['feed'] <= 2400
                and number(recipe['min_mm3'], 1e-6, 100), 'invalid route parameters')
        paths = recipe['paths']
        require(isinstance(paths, list) and paths and all(isinstance(p, list)
                and 1 <= len(p) <= 8192 for p in paths)
                and sum(map(len, paths)) <= 240000, 'route size')
        for path in paths:
            for p in path:
                require(isinstance(p, list) and len(p) == 5 and
                        all(number(v, -1500, 1500) for v in p), 'invalid pose')
                require(mode != 'fixed' or p[3:] == [0, 0], 'nonvertical route')
    return t


def catalog(source, recipes):
    require(isinstance(recipes, list) and 0 < len(recipes) <= 32, 'recipe count')
    result = {}
    for recipe in recipes:
        tool = assembly(source['setup'], recipe)
        key = digest([recipe, tool])
        require(key not in result, 'duplicate recipe')
        result[key] = recipe
    return result


def plan(axis, source, recipe):
    setup = source['setup']
    tool = assembly(setup, recipe)
    job = axis('load', **source)
    require(job['setup'] == setup and job['code'] == source['code'], 'parent changed')
    require(not job['custom'], 'custom stock has no independent fine IPW')
    scope = axis('rest_scope')
    start = scope['end_line']
    prefix = source['code'].rstrip().rsplit('\n', 1)[0] + '\n'
    require(prefix.count('\n') + 1 == start, 'early terminator')
    if recipe['mode'] == 'fixed':
        require(scope['home'][3:] == [0, 0], 'nonvertical parent')
    op = recipe['op']
    if op == 'rest_auto':
        opts = {k: tool[k] for k in DIMENSIONS}
        opts.update({k: recipe[k] for k in REST - {'directions'}})
        try:
            result = axis(op, **opts, hl_directions=recipe['directions'])
        except NativeError as exc:
            if '个方向均未通过预演' not in str(exc) and '没有超差余料' not in str(exc):
                raise
            return dict(reason=str(exc))
        require(result['setup'] == setup and result['tool'] == tool['id'], 'assembly changed')
        require(0 < len(result['trials']) <= len(recipe['directions']), 'direction budget')
        detail = {k: result[k] for k in ('trials', 'stages', 'gain', 'seconds', 'blocked')}
        code = result['code']
    else:
        # Rebuild both IPWs from the very same NC. Never derive fine from coarse.
        coarse = axis('rest_blank', fine=False)
        fine = axis('rest_blank', fine=True)
        require(fine['pitch'] < coarse['pitch'] == setup['pitch'], 'wrong IPW pitch')
        staging = dict(source['geometry'], blank=coarse['blank'])
        axis('load', setup=setup, code='G0 Z26\nG0 Z25\nM30\n', geometry=staging)
        option = dict(tool=tool['id'], paths=recipe['paths'])
        result = axis(op, fine_blank=fine['blank'], options=[option],
                      **{k: recipe[k] for k in ROUTE - {'paths'}})
        detail, = result['options']
        require(detail['tool'] == tool['id'], 'route tool mismatch')
        if result['selected'] is None:
            return dict(reason=detail['reject'] or 'NO_ACCEPTED_ROUTE', detail=detail)
        require(result['selected'] == tool['id'] and detail['reject'] is None
                and detail['sweep']['passed'] is True and len(detail['removed']) == 2
                and min(detail['removed']) > 0, 'route evidence')
        code = prefix + result['code']
    require(code.startswith(prefix) and len(code) > len(prefix) and
            code.rstrip().endswith('\nM30'), 'not an append-only candidate')
    return dict(code=code, start=start, detail=detail)
