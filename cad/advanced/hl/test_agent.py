"""Geometric and feedback invariants. Never require a live machine."""
import copy
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import numpy as np

from .agent import generate, next_trial, quality
from .proposals import mesh, nearest, propose, station
from .test_hl import SRC

PLANE = np.array([[[-3., -3., 0.], [3., -3., 0.], [3., 3., 0.]],
                  [[-3., -3., 0.], [3., 3., 0.], [-3., 3., 0.]]])
SPANS = [[x, 0., .05, .15] for x in np.arange(-1., 1.1, .125)]


class ContactTests(unittest.TestCase):
    def test_closest_inside_edges_and_vertices(self):
        for query, point in [([1., 0., .1], [1., 0., 0.]), ([4., 0., 1.], [3., 0., 0.]),
                             ([-4., -5., 1.], [-3., -3., 0.])]:
            foot, normal = nearest(PLANE, np.array(query))
            np.testing.assert_allclose(foot, point)
            np.testing.assert_allclose(normal, [0, 0, 1])

    def test_cannot_touch_inside_a_sharp_corner(self):
        vertical = PLANE[:, :, [2, 0, 1]]
        corner = np.concatenate([PLANE, vertical])
        self.assertIsNone(station(corner, np.array([.01, 0., .01]), .2, .005))
        self.assertIsNotNone(station(corner, np.array([.4, 0., .1]), .2, .005))

    def test_direction_and_location_come_from_stock(self):
        first, seeds = propose(PLANE, SPANS, .4, .125, budget=1)
        second, _ = propose(PLANE, SPANS, .4, .125, budget=1, cross=True)
        self.assertEqual(len(first), 1)
        np.testing.assert_allclose(np.asarray(first[0])[:, 1], 0)
        np.testing.assert_allclose(np.asarray(first[0])[:, 2], .005)
        np.testing.assert_allclose(np.asarray(second[0])[:, 0], -1.)
        other, new = propose(PLANE, SPANS, .4, .125, budget=1, avoid=seeds)
        self.assertTrue(other)
        self.assertNotEqual(seeds, new)
        self.assertEqual(propose(PLANE, [], .4, .125), ([], []))

    def test_invalid_feedback_fails_closed(self):
        for interval in [[0, 1, 2, 2], [0, 1, 2, float('nan')], [1, 2, 3]]:
            with self.assertRaises(ValueError):
                propose(PLANE, [interval], .4, .125)
        with self.assertRaises(ValueError):
            mesh(SRC['geometry'])
        with self.assertRaises(ValueError):
            propose(PLANE, SPANS, .4, .125, clearance=.001)


class SearchTests(unittest.TestCase):
    def test_choose_by_worse_grid_and_react_to_obstruction(self):
        first = dict(params=next_trial([]), blocked=0, covered=3,
                     route=dict(removed=[1., .9], seconds=10.))
        second = dict(first, params=next_trial([first]), route=dict(removed=[3., .5], seconds=5.))
        self.assertGreater(quality(first), quality(second))
        self.assertFalse(next_trial([first, second])['cross'])
        second['route']['removed'] = [2., 1.]
        self.assertTrue(next_trial([first, second])['cross'])
        recovery = next_trial([dict(first, blocked=4)])
        self.assertGreater(recovery['clearance'], first['params']['clearance'])
        self.assertLess(recovery['reach'], first['params']['reach'])

    def trial(self, blocked=0, segments=3):
        events = []

        def axis(op, **kwargs):
            events.append(op)
            if op == 'load':
                self.assertEqual(kwargs['geometry']['blank'], 'parent-stock')
            if op == 'solve_axis':
                self.assertEqual(kwargs['gap'], .002)
                return dict(covered=3, blocked=0, paths=[[[1., 2., 3., 0., 0.], [2., 2., 3., 0., 0.]]])
            if op == 'route_plan':
                self.assertEqual(kwargs['fine_blank'], 'fine-stock')
                detail = dict(tool=1, removed=[1., .8], seconds=10., segments=segments, reject=None,
                              sweep=dict(blocked=blocked, passed=not blocked, margin_mm=.002))
                return dict(options=[detail], selected=1, code='G0 Z6\nM30\n')
        src = copy.deepcopy(SRC)
        src['setup']['tools'][0]['diameter'] = .4
        with tempfile.TemporaryDirectory() as tmp, patch('cad.advanced.hl.agent.mesh', return_value=PLANE):
            result = generate(axis, src, dict(spans=SPANS, left_mm=.05),
                              dict(pitch=.125, blank='parent-stock'), dict(pitch=.0625, blank='fine-stock'),
                              10, 1, 3, Path(tmp))
        self.assertEqual(events, ['solve_axis', 'load', 'route_plan'] * 3)
        return result

    def test_reset_each_trial_and_reject_move_overflow(self):
        self.assertEqual(len(self.trial()), 3)
        self.assertFalse(self.trial(segments=1_400_000))

    def test_cannot_accept_unsafe_high_gain_route(self):
        with self.assertRaisesRegex(ValueError, 'invalid route'):
            self.trial(blocked=1)


class ReachTests(unittest.TestCase):
    def test_plane_bound_is_one_sided(self):
        from .reach import cylinder_obstructed
        bound = cylinder_obstructed(-.36, .11)
        self.assertGreater(bound['lower_mm'], .11)
        self.assertIsNone(cylinder_obstructed(0., .11))

    def test_invalid_tool_or_short_triangle_cannot_prove_limit(self):
        from .reach import obstruction
        # Base Z=0 with free space above. The second face leans over the base.
        a, b = [-2., 0., 0.], [2., 0., 0.]
        tri = np.array([[a, b, [0., 3., 0.]], [b, a, [0., 1.5, 3.]]])
        job = copy.deepcopy(SRC)
        ground = dict(left_mm=.05, spans=[[0., .09, .05, .09]])
        with patch('cad.advanced.hl.reach.mesh', return_value=tri):
            proof = obstruction(job, ground)
            self.assertTrue(proof)
            job['setup']['tools'][0]['diameter'] = .1
            self.assertIsNone(obstruction(job, ground))
        with patch('cad.advanced.hl.reach.mesh', return_value=tri * .1):
            self.assertIsNone(obstruction(SRC, ground))

    def test_two_distinct_replays_must_agree(self):
        from .agent import confirm
        a = dict(project='p1', point=[1., 0., 0.], faces=[0, 1], tools={1: 'flat'})
        self.assertFalse(confirm(None, a))
        self.assertFalse(confirm(a, a))
        self.assertFalse(confirm(a, dict(a, project='p2', point=[2., 0., 0.])))
        self.assertTrue(confirm(a, dict(a, project='p2')))
