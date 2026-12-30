import copy
import json
from pathlib import Path
import unittest

from .benchmark import GOLDEN, TARGETS
from .candidates import assembly
from .repair import feedback, best, edit_plan
from .test_hl import SRC, SETUP, TOOL, REST, ROUTE, report


class RepairTests(unittest.TestCase):
    def test_tapered_tool_requires_explicit_route(self):
        setup = dict(SETUP, tools=[dict(TOOL, taper=1.8)])
        self.assertEqual(assembly(setup, ROUTE)['id'], 1)
        with self.assertRaises(ValueError):
            assembly(setup, REST)
        for profile in ('v', 'bull', 'drill'):
            with self.assertRaises(ValueError):
                assembly(dict(SETUP, tools=[dict(TOOL, profile=profile)]), ROUTE)

    def test_anchors_and_strict_improvement(self):
        trials = json.loads(Path(__file__).with_name('trials.json').read_bytes())
        self.assertEqual(set(TARGETS), {'impeller', 'yoke'})
        for key, target in TARGETS.items():
            group = trials[key]
            parent = GOLDEN['cases'][key]
            chosen = best(group['trials'])
            self.assertEqual(chosen['parent'], parent['project'])
            self.assertEqual(chosen['label'], group['selected'])
            self.assertEqual(chosen['project'], target['project'])
            self.assertEqual(chosen['metrics']['high'], target['high'])
            self.assertEqual(chosen['verdict'] == 'SIM_QUALIFIED', target['qualified'])
            self.assertEqual(target['qualified'], not any(target['high'].values()))
            self.assertEqual(target['normal']['unresolved'], 0)
            self.assertTrue(target['sweep']['passed'])
            self.assertEqual(target['missing'], parent['missing'])
            self.assertTrue(all(x < y for x, y in zip(target['residual'], parent['residual'])))
        self.assertTrue(TARGETS['yoke']['qualified'])

    def test_unknown_and_wrong_parent_do_not_win(self):
        before = report(high=10)
        after = report()
        candidate = feedback(SRC, before, SRC, after, 'unverified')
        self.assertIsNone(best([candidate]))
        after['report']['routing'] = dict(sweep=after['guard'])
        accepted = feedback(SRC, before, SRC, after, 'good')
        self.assertEqual(best([candidate, accepted])['label'], 'good')
        after['guard']['passed'] = False
        self.assertIsNone(best([feedback(SRC, before, SRC, after, 'blocked')]))
        with self.assertRaises(ValueError):
            best([candidate, dict(accepted, parent='other')])
        wrong = copy.deepcopy(SRC)
        wrong['setup']['tolerance']['left_mm'] *= 2
        with self.assertRaises(ValueError):
            feedback(SRC, before, wrong, report(wrong), 'different tolerance')

    def test_edits_bind_utf8_and_reject_unreviewed_nc(self):
        original = dict(SRC, code='(槽)\nM30\n')
        changed = dict(SRC, code='(槽)\nG0 Z6\nM30\n')
        offset = len('(槽)\n'.encode())
        op = [offset, offset, 'G0 Z6\n']
        self.assertEqual(edit_plan(original, changed, [op])['edits'], [op])
        with self.assertRaises(ValueError):
            edit_plan(original, changed, [])
        with self.assertRaises(ValueError):
            edit_plan(original, changed, [op, [1, 2, '']])
