"""Shadow-only experiments. No activation, overwrite, or machine transport."""
import json
from pathlib import Path
import time

from .candidates import require
from .evidence import assess
from .manifest import freeze
from .policy import features, rank
from .replay import digest, encode, isolated


def write_new(path, value):
    with Path(path).open('xb') as stream:
        stream.write(encode(value))


def read(path):
    return json.loads(Path(path).read_bytes())


def load_run(directory):
    root = Path(directory)
    run = read(root / 'run.json')
    require(run.pop('checksum') == digest(run), 'changed run')
    return run


def run(lib, source, config, out, *, policy=None, probes=None):
    start = time.monotonic()
    record, recipes = freeze(lib, source, config, probes)
    enumerate_all = record['split'] == 'train'
    require(not enumerate_all or (policy is None and record['budget'] >= len(recipes)),
            'training requires full enumeration')
    rev = digest(policy) if policy is not None else ('enumerate' if enumerate_all else 'baseline')
    record.update(policy=rev, trials=[], complete=False, decision='INCOMPLETE', ranking='STOP')
    out = Path(out)
    out.mkdir(parents=True, exist_ok=False)
    write_new(out / 'manifest.json', config)

    def call(action, **kwargs):
        remaining = record['timeout_s'] - (time.monotonic() - start)
        r = isolated(lib, action, remaining, **kwargs)
        require(r['engine'] == record['engine'], 'engine changed during replay')
        return r['data']

    def finish(decision, reason=None):
        if reason:
            record['reason'] = reason
        record.update(decision=decision, wall_s=time.monotonic() - start,
                      complete=decision != 'INCOMPLETE')
        write_new(out / 'run.json', dict(record, checksum=digest(record)))
        return record

    try:
        replay = call('inspect', source=source, probes=probes)
        write_new(out / 'base.json', replay)
        base = record['base'] = assess(replay, source, probes=probes)
        if base['verdict'] == 'SIM_QUALIFIED':
            return finish('KEEP_BASELINE')
        if base['verdict'] != 'REST_REQUIRED':
            return finish(base['verdict'])
        if replay['custom']:
            return finish('INCOMPLETE', 'no independent custom IPW')
        items = {k: features(source['setup'], replay['report']['solid'], r)
                 for k, r in recipes.items()}
        order, record['ranking'] = rank(items, policy, record['engine'],
                                        record['family'], record['mesh'],
                                        held_out=record['split'] != 'shadow')
        record['order'] = order
        best = None
        for key in order[:record['budget']]:
            t0 = time.monotonic()
            recipe = recipes[key]
            t = dict(parent=record['snapshot'], candidate=key, features=items[key],
                     planner=recipe['op'], tool=recipe['tool'], verdict='INCOMPLETE')
            record['trials'].append(t)
            proposal = call('plan', source=source, recipe=recipe)
            t['planning_s'] = time.monotonic() - t0
            t['detail'] = proposal.get('detail')
            if 'code' not in proposal:
                t.update(verdict='REJECTED', reasons=[proposal['reason']], wall_s=t['planning_s'])
                continue
            candidate = dict(source, code=proposal['code'])
            t.update(project=digest(candidate), from_line=proposal['start'])
            result = call('inspect', source=candidate, start=t['from_line'], probes=probes)
            write_new(out / (key + '.json'), result)
            t.update(assess(result, candidate, recipe=recipe, probes=probes,
                            before=base['metrics']))
            t['wall_s'] = time.monotonic() - t0
            if t['verdict'] == 'INCOMPLETE':
                return finish('INCOMPLETE', 'missing candidate evidence')
            if t['verdict'] == 'SIM_QUALIFIED':
                if best is None or result['total'] < best[0]:
                    best = (result['total'], key, candidate)
                if not enumerate_all:
                    break
        if best is not None:
            record.update(cycle_s=best[0], chosen=best[1])
            write_new(out / 'review.axis', best[2])
            return finish('SIM_QUALIFIED')
        if any(t['verdict'] == 'PROGRESS' for t in record['trials']):
            return finish('PROGRESS')
        if record['trials'] and all(t['verdict'] == 'BLOCKED' for t in record['trials']):
            return finish('NO_SOLUTION', 'all attempted proposals blocked')
        return finish('NO_SOLUTION', 'candidate budget exhausted')
    except (RuntimeError, TimeoutError, ValueError, KeyError, TypeError, OSError) as exc:
        if record['trials'] and record['trials'][-1]['verdict'] == 'INCOMPLETE':
            record['trials'][-1].update(reasons=[str(exc)], wall_s=time.monotonic() - t0)
        return finish('INCOMPLETE', str(exc))


def feedback(directory, choice, reason):
    result = load_run(directory)
    require(choice in ('accept', 'reject', 'revise') and reason.strip(), 'feedback fields')
    if choice == 'accept':
        require(result['decision'] == 'SIM_QUALIFIED', 'no qualified proposal')
        chosen = next(t for t in result['trials'] if t['candidate'] == result['chosen'])
        require(chosen['project'] == digest(read(Path(directory) / 'review.axis')),
                'edited proposal needs replay')
    write_new(Path(directory) / 'review.json',
              dict(run=digest(result), choice=choice, reason=reason, at=time.time()))
