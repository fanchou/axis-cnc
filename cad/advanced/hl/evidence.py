"""The learner cannot change these hard gates. Unknown evidence never wins."""
from .candidates import number, require
from .replay import digest

REV = 'rest-audit-1'


def micro_evidence(v, blocked):
    audit = v['micro']
    guard = audit['sweep']
    require(audit['complete'] is True and 0 < audit['tiles'] <= 250
            and 0 < audit['rays'] <= 6400000 and len(audit['step']) == 2
            and all(number(x, 1e-9, .02500001) for x in audit['step']), 'micro coverage')
    require(guard['moves'] > 0 and number(audit['peak_um'], 0, 1e12)
            and number(audit['peak_load'], 0, 1e12) and audit['limit_um'] == 20
            and number(audit['removed_mm3'], 1e-12, 1e12), 'micro load evidence')
    require(all(number(audit[key], 0, 1e12) for key in (
        'missing_mm3', 'prior_missing_mm3', 'residual_mm3', 'prior_residual_mm3')),
        'micro volume')
    high, deep = audit['outside']
    require(all(type(x) is int and x >= 0 for x in [high, deep, *audit['before']])
            and len(audit['before']) == 2, 'micro counts')
    if (audit['safe'] is not True or audit['peak_um'] > 20 or audit['peak_load'] > 1
            or guard['passed'] is not True or guard['blocked'] != 0
            or not number(guard['margin_mm'], .002 + audit['peak_um']/1000 - 1e-12, 2)
            or deep or audit['deep'] or high > audit['before'][0]
            or audit['missing_mm3'] > audit['prior_missing_mm3'] + 1e-9
            or audit['residual_mm3'] > audit['prior_residual_mm3'] + 1e-9):
        blocked.append('MICRO_AUDIT')
    if v['qualified'] and (high or audit['passed'] is not True):
        blocked.append('MICRO_REMAINS')
    return high


def assess(replay, source, *, recipe=None, probes=None, before=None):
    """Source is always the exact input to an independent whole-project replay."""
    blocked, unknown = [], []
    metrics = {}
    try:
        require(replay['project'] == digest(source), 'project binding')
        v = replay['report']
        if v['alarm'] is not None:
            blocked.append('ALARM')
        if replay['ended'] is not True or v['unavailable'] != []:
            unknown.append('UNFINISHED_OR_UNAVAILABLE')
        f = v['refine']
        require(type(v['qualified']) is bool, 'qualification')
        total = replay['total']
        require(number(total, 1e-9, 1e12), 'invalid duration')
        require(0 < f['fine'] < f['coarse'] == source['setup']['pitch'], 'grid mismatch')
        # A refined grid can produce a different angular subdivision.
        # Both replays must reach their *own* independently parsed program end.
        require(f['ended'] is True and number(f['total'], 1e-9, 1e12), 'refined end')
        micro = any(t.get('profile') == 'micro_ball' for t in source['setup']['tools'])
        local_high = micro_evidence(v, blocked) if micro else 0
        high = {}
        for name, r in [('base', v), ('fine', f)]:
            if r['alarm'] is not None:
                blocked.append(name + '_ALARM')
            expected_time = total if name == 'base' else f['total']
            if not number(r['time'], 0, 1e12) or abs(expected_time - r['time']) >= .001:
                unknown.append(name + '_TIME')
            s = r['support']
            if (s['bodies'], s['loose'], s['unsupported']) != (1, 0, 0):
                blocked.append(name + '_SUPPORT')
            require(r['solid']['available'] is True and r['profile']['points'] > 0,
                    'missing geometry')
            require(r['profile']['limits'] == source['setup']['tolerance'], 'tolerance')
            if r['profile']['deep'] or r['solid']['deep']:
                blocked.append(name + '_OVERCUT')
        if replay['flip'] is not None and v['transfer']['passed'] is not True:
            blocked.append('TRANSFER')
        if v['step'] is not None and v['step']['failed'] != 0:
            blocked.append('GAUGES')
        if v['routing'] is not None and v['routing']['sweep']['passed'] is not True:
            blocked.append('ROUTING')
        for load in [v['process']['ratio'], f['peak_load']]:
            require(number(load, 0, 1e12), 'invalid load')
            if load > 1:
                blocked.append('OVERLOAD')
        require(v['normal']['measured'] > 0, 'normal coverage')
        if v['bores']['omitted']:
            unknown.append('OMITTED_BORES')
        for name in ('normal', 'bores'):
            if v[name]['deep']:
                blocked.append(name + '_DEEP')
            if v[name]['unresolved']:
                unknown.append(name + '_UNRESOLVED')
            high[name] = v[name]['high']
        if probes is not None:
            extra = replay['probes']
            require(extra['hash'] == digest(probes) and
                    extra['count'] == len(probes['rows']) > 0, 'external coverage')
            if extra['deep']:
                blocked.append('PROBE_OVERCUT')
            if extra['unresolved']:
                unknown.append('PROBE_UNRESOLVED')
            high['probes'] = extra['high']
        lateral = v['lateral']
        views = dict(base=v, fine=f, x=lateral['x'], y=lateral['y'])
        for name, view in views.items():
            band = view['surface_band']
            require(isinstance(band['unresolved'], list) and len(band['unresolved']) == 2,
                    'band coverage')
            if band['unresolved'] != [0, 0]:
                unknown.append(name + '_BAND_UNRESOLVED')
            high[name], deep = band['outside']
            if deep:
                blocked.append(name + '_BAND_OVERCUT')
        for name, r in [('x', lateral['x']), ('y', lateral['y'])]:
            require(r['available'] and r['refined']['factor'] == 4, 'lateral coverage')
            high[name + '_fine'], deep = r['refined']['outside']
            if deep:
                blocked.append(name + '_REFINED_OVERCUT')
        high['adaptive'], deep = v['adaptive']['outside']
        if deep:
            blocked.append('ADAPTIVE_OVERCUT')
        if recipe is not None:
            scope, guard = replay['scope'], replay['guard']
            require(before is not None and scope['moves'] == guard['moves'] > 0
                    and guard['margin_mm'] == .002, 'sweep coverage')
            if guard['passed'] is not True or guard['blocked'] != 0:
                blocked.append('SWEEP')
            if scope['tools'] != [recipe['tool']]:
                blocked.append('WRONG_TOOL')
            if recipe['mode'] == 'fixed' and scope['fixed'] is not True:
                blocked.append('ROTARY')
            if recipe['op'] == 'route_plan' and v['routing'] is None:
                unknown.append('MISSING_ROUTE')
        residual = [r['solid']['residual_mm3'] for r in (v, f)]
        missing = [r['solid']['missing_mm3'] for r in (v, f)]
        require(all(type(n) is int and n >= 0 for n in high.values()), 'invalid count')
        require(all(number(n, 0, 1e12) for n in residual + missing), 'invalid volume')
        metrics = dict(high=high, residual=residual, missing=missing, cycle_s=total)
        if before is not None:
            if any(n > m + 1e-6 for n, m in zip(missing, before['missing'], strict=True)):
                blocked.append('NEW_SHORTAGE')
            if any(n > before['high'][k] for k, n in high.items()):
                blocked.append('WORSE_OUTSIDE')
        # Unknown failure modes may not be classified by a volume delta.
        if v['qualified'] and not local_high and not any(high.values()):
            verdict = 'SIM_QUALIFIED'
        elif not local_high and not any(high.values()):
            unknown.append('UNEXPLAINED_FAILURE')
        elif before is None:
            verdict = 'REST_REQUIRED'
        elif (all(a - b >= .001 for a, b in zip(before['residual'], residual, strict=True))
              and any(n < before['high'][k] for k, n in high.items())):
            verdict = 'PROGRESS'
        else:
            verdict = 'NO_GAIN'
    except (KeyError, ValueError, TypeError, IndexError, OverflowError) as exc:
        unknown.append(str(exc))
    if blocked or unknown:
        verdict = 'BLOCKED' if blocked else 'INCOMPLETE'
    return dict(verdict=verdict, reasons=blocked + unknown, metrics=metrics)
