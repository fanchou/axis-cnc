"""Regression tests for NC screening; no project is installed by these tests."""
import FreeCAD
import unittest
from select_axis520 import shortlist

class RankTest(unittest.TestCase):
    baseline=dict(report=dict(solid=dict(high=40),normal=dict(high=12)),
        step=dict(high=4,unresolved=1),setup=dict(tolerance=dict(over_mm=.02)))
    def note(self,**update):
        n=dict(gain=2.,extra_missing=0.,deep=0,high=38,normal=dict(high=12,deep=0),
            step_high=4,over_step=.004,step_unresolved=0,total=20)
        return {**n,**update}

    def test_reject_regression_or_partial_run(self):
        for note in [None,self.note(deep=1),self.note(extra_missing=.001),self.note(gain=-1),
                     self.note(high=41),self.note(normal=dict(high=13,deep=0)),self.note(normal=dict(high=11,deep=1)),
                     self.note(over_step=.02001),self.note(step_high=5),self.note(step_unresolved=2)]:
            self.assertEqual(shortlist(self.baseline,dict(trial=note)),[])

    def test_prefers_less_excess_then_faster_and_respects_time_budget(self):
        trials={'a':self.note(total=38),'b':self.note(total=29),'c':self.note(gain=1.,total=20)}
        self.assertEqual(shortlist(self.baseline,trials),['b','a','c'])
        self.assertEqual(shortlist(self.baseline,trials,25),['c'])
        self.assertEqual(shortlist(self.baseline,trials,19),[])

if __name__=='__main__': unittest.main()
