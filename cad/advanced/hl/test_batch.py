import copy
import unittest

import numpy as np

from .evidence import PAGE, assess, check_windows
from .root_batch import direct, feedback, floor_lanes, ridges
from .test_hl import SRC, report
from .test_micro import TOOL


def paged_report():
    r = report()
    n = PAGE+1
    e = dict(moves=n, pages=2, page_size=PAGE, complete=True, removed=4.,
             executed=n, volume_samples=n+1)
    r['report']['execution'] = e
    fine = dict(e, moves=n+5, executed=n+5, removed=5., volume_samples=n+6)
    r['report']['refine'].update(volume=5., old_volume=4., execution=fine)
    first = dict(e, executed=PAGE, volume_samples=PAGE+1, complete=False, removed=2.)
    r.update(segments=n, segmented=True, boundaries=[
        dict(start=0, end=PAGE, target=PAGE, initial_removed=0., removed=2.,
             time=.8, alarm=None, execution=first),
        dict(start=PAGE, end=n, target=n, initial_removed=2., removed=4.,
             time=1., alarm=None, execution=copy.copy(e))])
    return r


class Continuity(unittest.TestCase):
    def test_different_subdivision_in_refined_grid(self):
        r = paged_report()
        self.assertEqual(assess(r, SRC)['verdict'], 'SIM_QUALIFIED')
        r['report']['refine']['execution']['executed'] -= 1
        self.assertEqual(assess(r, SRC)['verdict'], 'INCOMPLETE')
        self.assertEqual(assess(dict(report(), segments=1400001), SRC)['verdict'], 'INCOMPLETE')

    def test_no_dropped_reordered_or_reset_stock(self):
        for change in [dict(start=PAGE+1), dict(initial_removed=0.), dict(time=.7),
                       dict(end=PAGE), dict(alarm='interlock'), dict(removed=5.)]:
            r = paged_report()
            r['boundaries'][-1].update(change)
            self.assertEqual(assess(r, SRC)['verdict'], 'INCOMPLETE')
        for sl in (slice(1), slice(None, None, -1)):
            r = paged_report()
            r['boundaries'] = r['boundaries'][sl]
            self.assertEqual(assess(r, SRC)['verdict'], 'INCOMPLETE')

    def test_micro_windows_are_disjoint_and_budgeted(self):
        a = dict(tiles=251, rays=6408000, batches=[
            dict(start=0, tiles=250, rays=6400000), dict(start=250, tiles=1, rays=8000)])
        check_windows(a, True)
        with self.assertRaises(ValueError):
            check_windows(a, False)
        for change in [dict(start=1), dict(tiles=251), dict(rays=6400001), dict(rays=6250000)]:
            b = copy.deepcopy(a)
            b['batches'][0].update(change)
            with self.assertRaises(ValueError):
                check_windows(b, True)


class BatchGeometry(unittest.TestCase):
    def test_filter_by_actual_stock_and_finite_edge(self):
        from .candidates import assembly
        tri = np.array([[[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
                        [[1., 0., 0.], [0., 0., 0.], [0., .6, .8]]])
        self.assertFalse(ridges(tri, dict(spans=[[2, .193, .02, .14]]), TOOL))
        row, = ridges(tri, dict(spans=[[.5, .193, .02, .14]]), TOOL)
        self.assertEqual(row['hits'], 1)
        assembly(dict(tools=[TOOL], pitch=.25), dict(op='route_plan', mode='simultaneous',
                 tool=1, paths=[direct(row, TOOL)], feed=4, min_mm3=.00001, split=0))
        for x, y, z, tilt, c in direct(row, TOOL):
            a, b = np.radians([tilt, c])
            center = np.array([x, y, z]) + .09*np.array(
                [np.sin(a)*np.sin(b), np.sin(a)*np.cos(b), np.cos(a)])
            self.assertAlmostEqual(center[2], .0965)
            self.assertAlmostEqual(.8*center[1]-.6*center[2], .0965)
            self.assertLessEqual(abs(c), 90)

    def test_lane_follows_offset_stock_and_stops_on_empty_map(self):
        tri = np.array([[[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
                        [[1., 0., 0.], [0., 0., 0.], [0., 0., 1.]]])
        regions = dict(spans=[[.26, .56, .05, .07], [.52, .57, .05, .08]])
        self.assertFalse(ridges(tri, regions, TOOL))
        lane, = floor_lanes(tri, regions, TOOL)
        self.assertEqual(lane['hits'], 2)
        for x, y, z, *_ in lane['curve']:
            self.assertTrue(0 <= x <= 1)
            self.assertTrue(.49 < y < .57)
        self.assertFalse(floor_lanes(tri, dict(spans=[]), TOOL))

    def test_local_hot_feed_keeps_prefix_and_modal_state(self):
        code = 'G1 X0 F4\nG1 X1\nG1 X2\nF0.2 G1 X3\nM30\n'
        adjusted, edits = feedback(code, 100, {'20': 2., '101': 2.0, '103': 2.2})
        self.assertEqual(adjusted, 'G1 X0 F4\nF2.200 G1 X1\nF4 G1 X2\nF0.100 G1 X3\nM30\n')
        self.assertEqual(set(edits), {'101', '103'})
        for invalid in ({'20': 2.}, {'999': 2.}, {'103': float('nan')}, {'104': 2.}):
            with self.assertRaises(ValueError):
                feedback(code, 100, invalid)
        with self.assertRaises(ValueError):
            feedback('F0.01 G1 X3\n', 100, {'100': 1.8})


class CompoundContact(unittest.TestCase):
    def test_no_contacts_on_empty_stock_or_missing_orientations(self):
        from .root_polish import contacts
        from unittest.mock import Mock, patch
        axis = Mock(return_value=dict(covered=1, blocked=0, paths=[]))
        self.assertEqual(contacts(axis, None, dict(spans=[]), TOOL, 0), [])
        axis.assert_not_called()
        with patch('cad.advanced.hl.root_polish.propose', return_value=([[[0.]*6]*2], [])):
            with self.assertRaises(ValueError):
                contacts(axis, None, dict(spans=[[1, 2, 0, 1]]), TOOL, 1)

    def test_compound_can_only_retime_new_cutting_lines(self):
        nc = '(HUB REST T13)\nG1 X0 F4\nM5\n(HUB REST T13)\nG1 X1 F4\nM30\n'
        adjusted, edits = feedback(nc, 42, {'40': 3., '43': 4., '46': 2.})
        self.assertEqual(len(edits), 2)
        self.assertEqual(adjusted.count('(HUB REST T13)'), 2)
        self.assertEqual(adjusted.splitlines()[1].strip(), 'F1.100 G1 X0')
        self.assertEqual(adjusted.splitlines()[4].strip(), 'F2.200 G1 X1')

    def test_fine_map_requires_independent_pitch_and_matching_reference(self):
        from .root_polish import refined_regions
        from unittest.mock import Mock
        axis = Mock()
        with self.assertRaises(ValueError):
            refined_regions(axis, SRC, dict(pitch=SRC['setup']['pitch'], blank='fine'))
        axis.assert_not_called()
        axis.side_effect = [{}, dict(stl='changed')]
        with self.assertRaisesRegex(ValueError, 'changed fine reference'):
            refined_regions(axis, SRC, dict(pitch=.0625, blank='fine'))
        setup = dict(SRC['setup'], pitch=.0625)
        original = SRC['geometry']['stl']
        expected = dict(left_mm=setup['tolerance']['left_mm'], columns=0, spans=[])
        axis.side_effect = [{}, dict(stl=original), dict(setup=setup, custom=True), expected]
        self.assertEqual(refined_regions(axis, SRC, dict(pitch=.0625, blank='fine')), expected)
        self.assertEqual(axis.call_args_list[-2].kwargs['geometry']['blank'], 'fine')
