"""Validate archived job, program and page bindings before publishing a compact comparison."""
import argparse
import json
from pathlib import Path

from cad.advanced.hl.evidence import check_pages, micro_evidence
from cad.advanced.hl.candidates import require
from cad.advanced.hl.replay import digest


def read(path):
    return json.loads(path.read_bytes())


def signed(path):
    record = read(path)
    checksum = record.pop('checksum')
    require(digest(record) == checksum, 'modified '+path.name)
    return record, checksum


def benchmark(folder):
    cases, engines, commits = {}, set(), set()
    for file in sorted(folder.glob('workpieces-*/summary.json')):
        batch = read(file)
        engines.add(batch['engine'])
        commits.add(batch['commit'])
        require(batch['passed'] and batch['suite'] == dict(count=26, faults=4, failed=[]),
                'failed control')
        for row in batch['cases']:
            k, pages = row['key'], row['segmented']
            require(k not in cases and not row['failed'] and not pages['failed'], 'regression '+k)
            if k == 'plate':
                require(pages['mode'] == 'CUSTOM_STOCK_REJECTED', 'custom segmented stock')
            else:
                require(row['gate'] == pages['gate'] and pages['execution']['complete']
                        and pages['fine']['complete'], 'page parity '+k)
            case = dict(gate=row['gate'], project=row['project'], segments=row['segments'],
                        parity=pages['mode'])
            if row.get('parent'):
                require(not row['parent']['failed'], 'control '+k)
                case['parent_gate'] = row['parent']['gate']
            cases[k] = case
    require(len(cases) == 11 and len(engines) == len(commits) == 1, 'incomplete matrix')
    return dict(commit=commits.pop(), engine=engines.pop(), cases=cases, controls=26,
                deliberate_faults=4, qualified=sum(v['gate']=='SIM_QUALIFIED' for v in cases.values()))


def whole(folder, name):
    r = read(folder/name)
    check_pages(r)
    v = r['report']
    f, m, n = v['refine'], v['micro'], v['normal']
    blocked = []
    micro_evidence(v, blocked)
    require(not blocked and not r['custom'] and r['ended'] and f['ended']
            and not v['unavailable'] and not v['alarm'] and not f['alarm']
            and r['guard']['passed'] and not r['guard']['blocked']
            and r['guard']['moves'] == r['scope']['moves'] > 0 and r['guard']['margin_mm'] == .002,
            'incomplete inspection '+name)
    return dict(project=r['project'], cycle_s=r['total'], refined_cycle_s=f['total'],
                coarse=v['execution'], fine=f['execution'], air_s=v['process']['air'],
                scope=r['scope'], sweep=r['guard'], qualified=v['qualified'],
                micro={k: m[k] for k in ('peak_um', 'limit_um', 'outside', 'tiles', 'rays',
                                        'step', 'missing_mm3', 'removed_mm3', 'safe')},
                normal=dict(high=n['high'], deep=n['deep'], measured=n['measured'],
                            unresolved=n['unresolved'], max_mm=(n['left'] or {}).get('signed_mm')),
                residual=[v['solid']['residual_mm3'], f['solid']['residual_mm3']],
                missing=[v['solid']['missing_mm3'], f['solid']['missing_mm3']])


def retiming(folder, name):
    left = read(folder/name)
    right = read(folder/'timed.json')
    require([p['removed'] for p in left['boundaries']] ==
            [p['removed'] for p in right['boundaries']], 'changed stock at page boundary')
    v, w = left['report'], right['report']
    require(v['normal'] == w['normal'] and v['adaptive']['outside'] == w['adaptive']['outside']
            and left['total'] > right['total'] and v['refine']['total'] > w['refine']['total'],
            'different surface or no time gain')
    for a, b in [(v, w), (v['refine'], w['refine'])]:
        require(a['execution'] == b['execution'] and a['surface_band'] == b['surface_band']
                and all(a['solid'][key] == b['solid'][key] for key in ('residual_mm3', 'missing_mm3')),
                'timing altered geometry')
    for key in ('tiles', 'rays', 'step', 'outside', 'removed_mm3', 'missing_mm3', 'residual_mm3'):
        require(v['micro'][key] == w['micro'][key], 'micro change '+key)
    return len(left['boundaries'])


def proposal(folder, index, expected):
    p = read(folder/f'plan-{index}.json')
    require(digest(p) == expected, 'proposal digest')
    view = {k: p[k] for k in ('curves', 'direct', 'probes', 'fan', 'cross', 'solve') if k in p}
    row = p.get('preview', {})
    view.update(sha256=expected, accepted=row.get('tally', {}).get('accepted', 0),
                removed=row.get('removed'), reject=row.get('reject'))
    return view


def review(folder):
    log, checksum = signed(folder/'decision.json')
    parent = whole(folder, 'before.json')
    out = dict(engine=log['engine'], checksum=checksum, result=log['result'],
               final=log['final'], parent=parent,
               edits={p.name:len(read(p)) for p in sorted(folder.glob('feeds-*.json'))})
    if 'rounds' in log:
        timing, ts = signed(folder/'timing.json')
        after = whole(folder, 'timed.json')
        require(timing['parent'] == parent['project'] and timing['engine'] == log['engine']
                and timing['timed'] == after['project'] == log['initial'], 'timing binding')
        out.update(before=timing['before'], links=timing['plan'], timing_checksum=ts,
                   matched_pages=retiming(folder,'before.json'), timed=after, rounds=[])
        current = after
        for i, record in enumerate(log['rounds']):
            require(record['parent'] == current['project'], 'unreviewed inherited stock')
            row = dict(preview=proposal(folder, i, record['plan']), trials=record['checked'])
            if 'selected' in record:
                trial = record['selected']
                current = whole(folder, f'whole-{i}-{trial}.json')
                chosen = row['trials'][trial]
                require(chosen['project'] == current['project'] and not chosen['reasons']
                        and chosen['verdict'] in ('PROGRESS','SIM_QUALIFIED'), 'round selection')
                row.update(selected=trial, approved=current)
            out['rounds'].append(row)
    else:
        require(log['parent'] == parent['project'], 'compound parent')
        out.update(plans=[proposal(folder,i,h) for i,h in enumerate(log['plans'])],
                   trials=log['checked'])
        current = parent
        if 'selected' in log:
            trial = log['selected']
            name = f'whole-{trial}.json'
            current = whole(folder, name)
            chosen = log['checked'][trial]
            require(chosen['project'] == current['project'] and not chosen['reasons']
                    and chosen['verdict'] in ('PROGRESS','SIM_QUALIFIED'), 'compound selection')
            out.update(selected=trial, approved=current)
            if 'links' in log:
                current = whole(folder, 'timed.json')
                out.update(matched_pages=retiming(folder,name), timed=current, links=log['links'])
    require(log['final'] == current['project'] and log['result']['metrics']['cycle_s'] ==
            current['cycle_s'], 'final binding')
    return out


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('root', type=Path)
    root = parser.parse_args().root
    result = {'regression': benchmark(root/'regression')}
    for folder in sorted(root.iterdir()):
        if folder.name != 'regression':
            result[folder.name] = review(folder)
    for name, entry in result.items():
        payload = json.dumps(entry, sort_keys=True, ensure_ascii=False, allow_nan=False,
                             separators=(',', ':'))
        print('HUB_EVIDENCE', name, payload)
    Path('hub-regression.json').write_text(json.dumps(result, indent=2, ensure_ascii=False)+'\n')
