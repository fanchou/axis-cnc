"""Per-project search feedback. No model or training-set mutation."""
from .candidates import require
from .evidence import assess
from .replay import digest

VIEWS = ('base', 'fine', 'x', 'y', 'x_fine', 'y_fine', 'adaptive', 'normal', 'bores')


def feedback(parent, baseline, project, replay, label):
    """Score a complete replay relative to its locked ancestor, including lateral views."""
    require(project['geometry'] == parent['geometry'], 'geometry changed')
    setup, tools = parent['setup'], project['setup']['tools']
    require(tools[:len(setup['tools'])] == setup['tools'] and
            project['setup'] == dict(setup, tools=tools), 'changed setup or parent tools')
    original = assess(baseline, parent)
    require(original['metrics'] and original['verdict'] in ('REST_REQUIRED', 'BLOCKED'),
            'invalid parent')
    decision = assess(replay, project, before=original['metrics'])
    row = dict(label=label, parent=digest(parent), project=digest(project), **decision)
    if decision['verdict'] not in ('PROGRESS', 'SIM_QUALIFIED'):
        return row
    report = replay['report']
    sweep = (report.get('routing') or {}).get('sweep') or {}
    if not (sweep.get('passed') is True and sweep.get('blocked') == 0 and
            sweep.get('margin_mm') == .002 and sweep.get('moves', 0) > 0):
        row.update(verdict='INCOMPLETE', reasons=['SWEEP_COVERAGE'])
        return row
    metrics = decision['metrics']
    old = original['metrics']
    # Each view has its own sampling density. Do not add raw column counts.
    row['remaining'] = {k: metrics['high'][k] / max(1, old['high'][k]) for k in VIEWS}
    row['gain'] = [a - b for a, b in zip(old['residual'], metrics['residual'], strict=True)]
    row['sweep_moves'] = sweep['moves']
    return row


def best(trials):
    """Rank validated candidates only. Even the best PROGRESS row cannot release NC."""
    require(len({r['parent'] for r in trials}) == 1, 'mixed or missing parents')
    eligible = [r for r in trials if r['verdict'] in ('SIM_QUALIFIED', 'PROGRESS')
                and not r['reasons'] and min(r['gain']) >= .001]
    if not eligible:
        return None

    def score(r):
        ratios = [r['remaining'][k] for k in VIEWS]
        return (r['verdict'] != 'SIM_QUALIFIED', max(ratios), sum(ratios),
                -min(r['gain']), r['metrics']['cycle_s'], r['project'])
    return min(eligible, key=score)


def edit_plan(parent, project, ranges):
    """Bind replacements to exact UTF-8 offsets in the historical optimized NC."""
    original = parent['code'].encode()
    signature = 0xcbf29ce484222325
    for byte in original:
        signature = ((signature ^ byte) * 0x100000001b3) & ((1 << 64) - 1)
    cursor, chunks = 0, []
    for start, end, replacement in ranges:
        require(cursor <= start <= end <= len(original), 'invalid repair interval')
        chunks.extend((original[cursor:start], replacement.encode()))
        cursor = end
    require(b''.join(chunks + [original[cursor:]]) == project['code'].encode(), 'NC mismatch')
    return dict(source=signature, tools=project['setup']['tools'], edits=ranges)
