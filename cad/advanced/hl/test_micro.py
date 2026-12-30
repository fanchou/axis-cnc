"""Independent micro evidence can veto even an otherwise perfect whole part."""
import unittest

from .candidates import assembly
from .evidence import assess
from .test_hl import ROUTE, SRC, report
from .micro_search import crease, poses, remains, retime

TOOL = dict(id=1, profile='micro_ball', ball=True, teeth=2, diameter=.18, taper=1,
            length=41, flute=36, shank=5, holder=18, tip=0, corner=0, angle=0)
SOURCE = dict(SRC, setup=dict(SRC['setup'], tools=[TOOL]))


class MicroEvidence(unittest.TestCase):
    def test_only_explicit_assembly_and_routing(self):
        self.assertEqual(assembly(SOURCE['setup'], ROUTE), TOOL)
        for change in [dict(flute=35), dict(diameter=.17), dict(shank=1), dict(ball=False)]:
            with self.assertRaises(ValueError):
                assembly(dict(SOURCE['setup'], tools=[dict(TOOL, **change)]), ROUTE)
        with self.assertRaises(ValueError):
            assembly(SOURCE['setup'], dict(ROUTE, op='rest_auto'))

    def test_foreign_or_incomplete_windows_cannot_pass(self):
        replay = report(SOURCE)
        self.assertEqual(assess(replay, SOURCE)['verdict'], 'INCOMPLETE')
        guard = dict(passed=True, moves=100, blocked=0, margin_mm=.003)
        local = dict(complete=True, safe=True, passed=True, tiles=2, rays=51200,
                     step=[.025, .025], outside=[0, 0], before=[11, 0], sweep=guard,
                     peak_um=1, peak_load=.2, limit_um=20, removed_mm3=.02, deep=0,
                     residual_mm3=.1, prior_residual_mm3=.12, missing_mm3=0, prior_missing_mm3=0)
        replay['report']['micro'] = local
        self.assertEqual(assess(replay, SOURCE)['verdict'], 'SIM_QUALIFIED')
        for change in [dict(complete=False), dict(rays=0), dict(step=[.025, .125]),
                       dict(peak_um=21), dict(peak_um=float('nan')), dict(peak_load=2),
                       dict(sweep=dict(guard, margin_mm=.002)), dict(sweep=dict(guard, blocked=1)),
                       dict(deep=1), dict(missing_mm3=.0001), dict(outside=[1, 0])]:
            replay['report']['micro'] = dict(local, **change)
            self.assertIn(assess(replay, SOURCE)['verdict'], ('INCOMPLETE', 'BLOCKED'))


class MicroSearch(unittest.TestCase):
    def test_bisector_matches_both_planes_without_named_coordinates(self):
        import numpy as np
        from unittest.mock import patch
        base = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]]
        side = [[1., 0., 0.], [0., 0., 0.], [0., .6, .8]]
        # The first face normal is +Z, the second is (0, .8, -.6).
        triangles = np.array([base, side])
        shift = np.array([13., -2., 7.])
        with patch('cad.advanced.hl.micro_search.mesh', return_value=triangles + shift):
            curve = crease(None, dict(faces=[0, 1], cosine=-.6), TOOL)
        for contact in curve:
            p = np.asarray(contact[:3]) + .09*np.asarray(contact[3:]) - shift
            self.assertAlmostEqual(p[2], .094)
            self.assertAlmostEqual(.8*p[1] - .6*p[2], .094)
            self.assertTrue(0 <= p[0] <= 1)

    def test_pose_alias_preserves_axis(self):
        import math

        def axis(p):
            a, c = map(math.radians, p[3:])
            return (math.sin(a)*math.sin(c), math.sin(a)*math.cos(c), math.cos(a))

        original, mirrored = poses([[[1, 2, 3, 25, -132], [1, 2, 3, 20, 161]]])
        for x, y in zip(original[0], mirrored[0], strict=True):
            self.assertEqual(x[:3], y[:3])
            self.assertLess(math.dist(axis(x), axis(y)), 1e-12)

    def test_feedback_only_reduces_feed_and_respects_minimum(self):
        self.assertEqual(retime('G1 X1 F2\nF4 G1 Y2\n', 2, 1), 'G1 X1 F0.900\nF1.800 G1 Y2\n')
        with self.assertRaises(ValueError):
            retime('F0.01 G1 X1', 2, 1)
        stock = dict(spans=[[1, 2, -3, -2]])
        self.assertTrue(remains(stock, [1, 2, -2.8]))
        self.assertFalse(remains(stock, [1, 2, -1.8]))

    def test_a_single_overflow_does_not_cancel_other_orientations(self):
        from .micro_search import exhausted
        self.assertFalse(exhausted(dict(options=[])))
        self.assertFalse(exhausted(dict(options=[dict(reject='MOVE_LIMIT'), dict(reject=None)])))
        self.assertTrue(exhausted(dict(options=[dict(reject='MOVE_LIMIT')])))
