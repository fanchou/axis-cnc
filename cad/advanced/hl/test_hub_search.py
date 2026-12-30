import copy
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import numpy as np

from . import hub_search as hub


class HubTests(unittest.TestCase):
    def test_probe_strips_include_measured_point_with_both_tangents(self):
        faces = np.array([[[-1., -1., 0.], [1., -1., 0.], [0., 1., 0.]]])
        hits = [dict(point=[0, 0, 0], normal=[0, 0, 1], signed_mm=.079)]
        strips, count = hub.traces(faces, [], hits, dict(diameter=.18), 0)
        self.assertEqual(count, 2)
        for strip in strips:
            np.testing.assert_allclose(strip[3], [0, 0, .0065, 0, 0, 1], atol=1e-10)
        self.assertAlmostEqual(np.dot(strips[0][0][:2], strips[1][0][:2]), 0.)
        hits[0]['normal'] = [0, 0, 0]
        with self.assertRaises(ValueError):
            hub.traces(faces, [], hits, dict(diameter=.18), 0)

    def test_timing_gain_requires_equivalence_and_sweep(self):
        evidence = dict(verdict='REST_REQUIRED', reasons=[],
                        metrics=dict(high={'normal': 1}, missing=[0, 0], residual=[1, 1]))
        micro = dict(tiles=1, rays=25600, step=[.025, .025], outside=[3, 0],
                     removed_mm3=1., residual_mm3=3., missing_mm3=0.)
        a = dict(total=50, segments=100, scope=dict(moves=15, end_line=6),
                 guard=dict(passed=True, blocked=0, moves=15, margin_mm=.002),
                 report=dict(execution={'moves': 100}, normal=dict(high=1), micro=micro,
                             refine=dict(total=51, execution={'moves': 110})))
        b = copy.deepcopy(a)
        b['total'] = 20
        b['scope']['end_line'] += 4
        b['report']['refine']['total'] = 21
        hub.unchanged(a, b, evidence, evidence)
        for path, value in [('segments', 99), ('guard.moves', 14), ('guard.passed', False),
                            ('report.micro.removed_mm3', 1.000001), ('report.micro.tiles', 2),
                            ('report.refine.total', 52), ('report.normal.high', 2),
                            ('report.refine.execution.moves', 109)]:
            c = copy.deepcopy(b)
            target = c
            *keys, key = path.split('.')
            for sub in keys:
                target = target[sub]
            target[key] = value
            with self.subTest(field=path), self.assertRaises(ValueError):
                hub.unchanged(a, c, evidence, evidence)
        other = copy.deepcopy(evidence)
        other['metrics']['missing'][1] = .00001
        with self.assertRaises(ValueError):
            hub.unchanged(a, b, evidence, other)

    def test_rejected_trial_never_becomes_parent(self):
        source = dict(code='G90\nM30\n')
        current = dict(verdict='REST_REQUIRED', metrics={})
        rejected = dict(verdict='BLOCKED', reasons=['SWEEP'], metrics={})
        first = ('G90\n', 2, {'recipe': {}}, 'G1 X1 F2\nM30\n')
        trial = dict(project='unsafe', report={}, segments=5)
        with tempfile.TemporaryDirectory() as tmp, \
                patch.object(hub, 'plan_round', side_effect=[first, ('', 0, {}, None)]) as plan, \
                patch.object(hub, 'inspect_all', return_value=trial), \
                patch.object(hub, 'assess', return_value=rejected):
            result = hub.search(None, '', source, {}, current, {}, Path(tmp), 2)
        self.assertEqual(plan.call_args_list[1].args[1], source)
        self.assertEqual(result['initial'], result['final'])
        self.assertNotIn('selected', result['rounds'][0])

    def test_fan_starts_at_probe_and_stays_on_surface(self):
        from .hub_finish import fan
        faces = np.array([[[-3., -3., 0.], [3., -3., 0.], [0., 3., 0.]]])
        high = dict(point=[0, 0, 0], normal=[0, 0, 1], signed_mm=.057)
        paths = fan(faces, [high], dict(diameter=.18))
        self.assertEqual(len(paths), 12)
        for path in paths:
            np.testing.assert_allclose(path[0], [0, 0, .005, 0, 0, 1], atol=1e-10)
            np.testing.assert_allclose(np.asarray(path)[:, 2], .005, atol=1e-10)
            self.assertAlmostEqual(np.linalg.norm(path[-1][:2]), .85)
        self.assertEqual(fan(faces + 5, [high], dict(diameter=.18)), [])

    def test_extended_scope_must_cover_every_new_move(self):
        from .hub_finish import check_scope
        old = dict(segments=100, scope=dict(tools=[13], moves=20))
        new = dict(segments=200, scope=dict(tools=[13], moves=120))
        check_scope(new, old, dict(id=13))
        new['scope']['moves'] -= 1
        with self.assertRaises(ValueError):
            check_scope(new, old, dict(id=13))
