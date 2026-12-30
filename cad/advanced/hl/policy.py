"""Small, auditable rules learned only from completed training replays."""
from collections import defaultdict
from fractions import Fraction

from .candidates import assembly, number, require
from .evidence import REV
from .replay import digest

SCHEMA = 'rest-policy-1'
WEIGHTS = {'SIM_QUALIFIED': 4, 'PROGRESS': 1, 'NO_GAIN': 0,
           'REJECTED': -1, 'BLOCKED': -2}


def features(setup, solid, recipe):
    """Pre-trial observations only. No filenames, tool numbers, absolute poses or outcomes."""
    tool = assembly(setup, recipe)
    d = tool['diameter']
    access = solid['access']
    volume = max(solid['residual_mm3'], 1e-9)
    view = ('top' if access['top_mm3'] / volume >= .6 else
            'hidden' if access['enclosed_mm3'] / volume >= .25 else 'mixed')
    context = [setup['material'], setup['round'], setup['bonded'], setup['drive']['full_tilt'],
               view, int(setup['height'] / min(setup['width'], setup['depth']) >= 1)]
    shape = [recipe['op'], recipe['mode'], tool['ball'], int(d / setup['pitch'] >= 24),
             int(tool['length'] / d > 8)]
    if recipe['op'] == 'rest_auto':
        shape.extend([round(recipe['step'] / d, 2), round(recipe['depth'] / d, 2),
                      recipe['angle'], recipe['c'], recipe['directions']])
    else:
        paths = recipe['paths']
        shape.extend([min(len(paths), 8), any(p[3] != 0 for path in paths for p in path)])
    return [context, shape]


def fit(records):
    # A repeated run must not multiply the vote of a single mesh.
    bins = defaultdict(dict)
    engines, meshes, families, keys = set(), set(), set(), {}
    for run in records:
        require(run['split'] == 'train' and run['audit'] == REV and
                run['policy'] == 'enumerate' and run['complete'], 'training provenance')
        engines.add(run['engine'])
        families.add(run['family'])
        meshes.add(run['mesh'])
        for t in run['trials']:
            require(t['parent'] == run['snapshot'], 'stale trial')
            key = digest(t['features'])
            keys[key] = t['features']
            # Be conservative if indistinguishable recipes disagree on one mesh.
            score = WEIGHTS[t['verdict']]
            bins[key][run['mesh']] = min(bins[key].get(run['mesh'], score), score)
    require(len(engines) == 1 and bins, 'empty training set or mixed engines')
    rules = [dict(features=keys[k], votes=len(bins[k]), score=sum(bins[k].values()))
             for k in sorted(bins) if len(bins[k]) >= 2]
    require(0 < len(rules) <= 256, 'need 2 distinct meshes per rule, max 256 rules')
    return dict(schema=SCHEMA, audit=REV, engine=engines.pop(), rules=rules,
                meshes=sorted(meshes), families=sorted(families))


def rank(items, policy, engine, family, mesh, *, held_out=True):
    """Stable fallback for unfamiliar contexts, ties and out-of-scope engines."""
    original = list(items)
    if policy is None:
        return original, 'HOST_ORDER'
    require(set(policy) == {'schema', 'audit', 'engine', 'rules', 'meshes', 'families'}
            and policy['schema'] == SCHEMA, 'invalid policy')
    if policy['engine'] != engine or policy['audit'] != REV:
        return original, 'STALE_POLICY'
    if held_out:
        require(family not in policy['families'] and mesh not in policy['meshes'], 'training leakage')
    elif mesh in policy['meshes']:
        return original, 'TRAINING_MESH'
    require(0 < len(policy['rules']) <= 256, 'rule count')
    scores = {}
    for r in policy['rules']:
        n, s = r['votes'], r['score']
        key = digest(r['features'])
        require(set(r) == {'votes', 'score', 'features'} and type(n) is int and
                type(s) is int and 2 <= n <= len(policy['meshes']) and -2*n <= s <= 4*n
                and key not in scores, 'invalid rule')
        scores[key] = Fraction(s, n + 2)
    if any(digest(f) not in scores for f in items.values()):
        return original, 'UNKNOWN_CONTEXT'
    return sorted(items, key=lambda k: -scores[digest(items[k])]), 'MATCH'


def compare(pairs):
    """A pass means eligible for offline review. This never activates a policy."""
    seen, versions = set(), set()
    saved, comparable = 0, 0
    for a, b in pairs:
        require(a['snapshot'] == b['snapshot'] and a['snapshot'] not in seen
                and a['split'] == b['split'] == 'holdout' and a['policy'] == 'baseline'
                and a['audit'] == b['audit'] == REV
                and a['engine'] == b['engine'], 'unpaired or duplicate holdout')
        require(a['base'] == b['base'] and a['budget'] == b['budget']
                and a['policy'] != b['policy'], 'different parent or budget')
        seen.add(a['snapshot'])
        versions.add((a['engine'], b['policy']))
        for run in (a, b):
            trials = run['trials']
            ids = [t['candidate'] for t in trials]
            require(run['complete'] and len(trials) <= run['budget'] and
                    len(ids) == len(set(ids)) and ids == run.get('order', [])[:len(ids)]
                    and all(t['parent'] == run['snapshot'] and t['verdict'] in WEIGHTS
                            for t in trials), 'incomplete run')
            if run['decision'] == 'SIM_QUALIFIED':
                require(trials and trials[-1]['verdict'] == 'SIM_QUALIFIED'
                        and run['chosen'] == ids[-1] and number(run['cycle_s'], 1e-9, 1e12),
                        'unverified winner')
        if a['decision'] in ('KEEP_BASELINE', 'BLOCKED'):
            if b['decision'] != a['decision'] or a['trials'] or b['trials']:
                return 'REGRESSION'
            continue
        require(sorted(a['order']) == sorted(b['order']), 'different candidate pool')
        if a['decision'] == 'SIM_QUALIFIED':
            if b['decision'] != 'SIM_QUALIFIED' or b['cycle_s'] > a['cycle_s'] + 1e-6:
                return 'REGRESSION'
            comparable += 1
            saved += len(a['trials']) - len(b['trials'])
        elif a['decision'] == 'PROGRESS' and b['decision'] not in ('PROGRESS', 'SIM_QUALIFIED'):
            return 'REGRESSION'
    require(len(versions) == 1 and comparable, 'no comparable qualified holdout')
    return 'REVIEW' if saved > 0 else 'NO_GAIN'
