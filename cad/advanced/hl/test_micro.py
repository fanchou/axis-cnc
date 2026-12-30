"""Independent micro evidence can veto even an otherwise perfect whole part."""
import unittest

from .candidates import assembly
from .evidence import assess
from .test_hl import ROUTE, SRC, report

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
