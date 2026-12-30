import copy
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from .benchmark import CASES, GOLDEN
from .candidates import catalog, plan
from .evidence import assess, REV
from .experiment import run, load_run, feedback
from .manifest import freeze
from .policy import compare, fit, rank
from .replay import digest, file_hash, isolated

TOOL = dict(id=1, ball=True, diameter=2, flute=8, length=20, holder=16, shank=0,
            profile='standard', taper=0)
SETUP = dict(tools=[TOOL], pitch=.125, tolerance={'left_mm': .05, 'over_mm': .02},
             material='aluminum', round=False, bonded=True, drive={'full_tilt': False},
             height=6, width=20, depth=12)
SRC = dict(setup=SETUP, code='G0 Z25\nM30\n', geometry={'stl': 'YWJj'})
REST = dict(op='rest_auto', mode='fixed', directions=[0], angle=0, c=0, tool=1,
            step=.25, depth=.5, feed=380, rpm=8200)
ROUTE = dict(op='route_plan', mode='fixed', tool=1, paths=[[[0, 0, -1, 0, 0]]],
             feed=180, min_mm3=.002, split=1)
CONFIG = dict(family='slot', project=digest(SRC), split='shadow', recipes=[REST, ROUTE],
              budget=2, timeout_s=60, frame='AXIS_FINAL_MM', probes=None)


def report(src=SRC, high=0):
    band = dict(outside=[high, 0], unresolved=[0, 0])
    view = dict(time=1, alarm=None, support=dict(bodies=1, loose=0, unsupported=0),
                profile=dict(points=2, deep=0, limits=SETUP['tolerance']),
                solid=dict(available=True, deep=0, residual_mm3=high, missing_mm3=0,
                           access=dict(top_mm3=high, enclosed_mm3=0)), surface_band=band)
    side = dict(available=True, refined=dict(factor=4, outside=[0, 0]), surface_band=band)
    v = dict(view, qualified=not high, unavailable=[], step=None, routing=None,
             refine=dict(copy.deepcopy(view), ended=True, total=1, fine=.0625, coarse=.125, peak_load=.2),
             process=dict(ratio=.3), normal=dict(measured=2, high=0, deep=0, unresolved=0),
             bores=dict(omitted=0, deep=0, unresolved=0, high=0),
             lateral=dict(x=side, y=side), adaptive=dict(outside=[0, 0]))
    return dict(project=digest(src), report=v, ended=True, total=1, flip=None, custom=False,
                guard=dict(passed=True, moves=3, blocked=0, margin_mm=.002),
                scope=dict(moves=3, tools=[1], fixed=True))


class EvidenceTests(unittest.TestCase):
    def test_fail_closed(self):
        for path, value, expected in [
            ('ended', False, 'INCOMPLETE'), ('project', 'stale', 'INCOMPLETE'),
            ('report.alarm', {'line': 6}, 'BLOCKED'), ('report.refine.alarm', 1, 'BLOCKED'),
            ('report.support.bodies', 2, 'BLOCKED'), ('report.refine.support.loose', 1, 'BLOCKED'),
            ('report.profile.deep', 1, 'BLOCKED'), ('report.refine.peak_load', 1.001, 'BLOCKED'),
            ('report.process.ratio', float('nan'), 'INCOMPLETE'),
            ('report.solid.residual_mm3', float('inf'), 'INCOMPLETE'),
            ('report.normal.unresolved', 1, 'INCOMPLETE'), ('report.normal.deep', 1, 'BLOCKED'),
            ('report.bores.omitted', 1, 'INCOMPLETE'), ('report.refine.time', .7, 'INCOMPLETE'),
            ('report.lateral.x.refined.outside', [0, 1], 'BLOCKED'),
            ('report.adaptive.outside', [0, 1], 'BLOCKED'),
            ('report.unavailable', ['bores'], 'INCOMPLETE'),
            ('report.qualified', False, 'INCOMPLETE'), ('report.step', {'failed': 1}, 'BLOCKED'),
            ('report.refine.surface_band.unresolved', [0, 1], 'INCOMPLETE'),
            ('report.surface_band.outside', [0, 1], 'BLOCKED'),
            ('report.refine.profile', None, 'INCOMPLETE'),
        ]:
            with self.subTest(path=path):
                row = report()
                node = row
                names = path.split('.')
                for k in names[:-1]:
                    node = node[k]
                node[names[-1]] = value
                self.assertEqual(assess(row, SRC)['verdict'], expected)

    def test_refinement_clock(self):
        row = report()
        row['report']['refine'].update(time=1.01, total=1.01)
        self.assertEqual(assess(row, SRC)['verdict'], 'SIM_QUALIFIED')
        row['report']['refine']['ended'] = False
        self.assertEqual(assess(row, SRC)['verdict'], 'INCOMPLETE')

    def test_evidence_precedence(self):
        row = report()
        row['report']['alarm'] = {'line': 1}
        del row['report']['refine']
        self.assertEqual(assess(row, SRC)['verdict'], 'BLOCKED')
        self.assertEqual(assess(report(), SRC, probes={'rows': [[0]]})['verdict'], 'INCOMPLETE')

    def test_missing_or_unsafe_tail(self):
        before = assess(report(high=5), SRC)['metrics']
        for path, value, verdict in [
            ('scope.tools', [2], 'BLOCKED'), ('scope.fixed', False, 'BLOCKED'),
            ('scope.moves', 0, 'INCOMPLETE'), ('guard.passed', False, 'BLOCKED'),
            ('guard.margin_mm', 0, 'INCOMPLETE'),
        ]:
            with self.subTest(path=path):
                row = report()
                field, name = path.split('.')
                row[field][name] = value
                self.assertEqual(assess(row, SRC, before=before, recipe=REST)['verdict'], verdict)
        self.assertEqual(assess(report(), SRC, before=before, recipe=ROUTE)['verdict'], 'INCOMPLETE')

    def test_two_grids(self):
        before = assess(report(high=5), SRC)['metrics']
        def classify(row):
            return assess(row, SRC, recipe=REST, before=before)['verdict']
        self.assertEqual(classify(report()), 'SIM_QUALIFIED')
        self.assertEqual(classify(report(high=4)), 'PROGRESS')
        row = report(high=4)
        row['report']['refine']['solid']['residual_mm3'] = 5
        self.assertEqual(classify(row), 'NO_GAIN')
        row['report']['solid']['missing_mm3'] = .01
        self.assertEqual(classify(row), 'BLOCKED')


class CandidateTests(unittest.TestCase):
    def test_recipe_whitelist(self):
        for r in [dict(REST, tool=3), dict(REST, code='M30'), dict(REST, flow={}),
                  dict(REST, directions=[0, 1]), dict(REST, directions=[0, 0]),
                  dict(REST, op='export'), dict(REST, step=float('nan')),
                  dict(ROUTE, paths=[[[0, 0, 0, 20, 0]]]), dict(ROUTE, mode='indexed')]:
            with self.subTest(r=r), self.assertRaises(ValueError):
                catalog(SRC, [r])
        with self.assertRaises(ValueError):
            catalog(SRC, [REST, REST])
        with self.assertRaises(ValueError):
            catalog(dict(SRC, setup=dict(SETUP, tools=[TOOL, dict(TOOL, id=2, shank=3)])), [REST])

    def test_route_rebuilds_both_ipws(self):
        actions = []
        def axis(op, **p):
            actions.append(op)
            if op == 'load':
                if len(actions) > 1:
                    self.assertEqual(p['geometry']['blank'], 'coarse')
                return dict(p, custom=False)
            if op == 'rest_scope':
                return dict(end_line=2, home=[0, 0, 25, 0, 0])
            if op == 'rest_blank':
                return dict(pitch=.0625, blank='fine') if p['fine'] else dict(pitch=.125, blank='coarse')
            self.assertEqual(p['fine_blank'], 'fine')
            return dict(options=[dict(tool=1, reject=None)], selected=None)
        self.assertEqual(plan(axis, SRC, ROUTE)['reason'], 'NO_ACCEPTED_ROUTE')
        self.assertEqual(actions, ['load', 'rest_scope', 'rest_blank', 'rest_blank', 'load', 'route_plan'])
        self.assertNotIn('blank', SRC['geometry'])

    def test_timeout(self):
        with self.assertRaises(TimeoutError):
            isolated('none', 'inspect', 0)


class LoopTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.lib = Path(__file__)
        self.engine = file_hash(self.lib)

    def test_no_mutation_and_timeout(self):
        with patch(__package__ + '.experiment.isolated') as invoke:
            invoke.return_value = dict(data=report(), engine=self.engine)
            out = self.root / 'no-op'
            original = copy.deepcopy(SRC)
            r = run(self.lib, SRC, CONFIG, out)
            self.assertEqual(r['decision'], 'KEEP_BASELINE')
            self.assertEqual(invoke.call_count, 1)
            self.assertEqual(load_run(out), r)
            self.assertFalse((out / 'review.axis').exists())
            with self.assertRaises(ValueError):
                feedback(out, 'accept', 'missing candidate')
            with self.assertRaises(FileExistsError):
                run(self.lib, SRC, CONFIG, out)
            invoke.side_effect = TimeoutError('too slow')
            r = run(self.lib, SRC, CONFIG, self.root / 'timeout')
            self.assertEqual(r['decision'], 'INCOMPLETE')
            self.assertEqual(original, SRC)

    def test_snapshot(self):
        sig = freeze(self.lib, SRC, CONFIG)[0]['snapshot']
        self.assertNotEqual(sig, freeze(self.lib, SRC, dict(CONFIG, budget=1))[0]['snapshot'])
        for bad in [dict(CONFIG, budget=0), dict(CONFIG, checks=[]), dict(CONFIG, probes='required'),
                    dict(CONFIG, project='changed')]:
            with self.assertRaises(ValueError):
                freeze(self.lib, SRC, bad)

    def test_feedback_bound_to_candidate(self):
        out = self.root / 'trial'
        cand = dict(SRC, code='G0 Z25\nG1 Z24\nM30\n')
        replies = [report(high=2), dict(code=cand['code'], start=2), report(cand)]
        with patch(__package__ + '.experiment.isolated',
                   side_effect=[dict(engine=self.engine, data=v) for v in replies]):
            r = run(self.lib, SRC, CONFIG, out)
        self.assertEqual(r['decision'], 'SIM_QUALIFIED')
        (out / 'review.axis').write_text('{}')
        with self.assertRaises(ValueError):
            feedback(out, 'accept', 'edited')
        feedback(out, 'revise', 'needs review')
        with self.assertRaises(FileExistsError):
            feedback(out, 'reject', 'duplicate')
        (out / 'run.json').write_text('{"checksum": "changed"}')
        with self.assertRaises(ValueError):
            load_run(out)

    @staticmethod
    def training(mesh):
        return dict(snapshot=mesh, audit=REV, engine='v1', split='train', family='slot',
                    policy='enumerate', mesh=mesh, complete=True, trials=[
                        dict(candidate='a', parent=mesh, features=['a'], verdict='REJECTED'),
                        dict(candidate='b', parent=mesh, features=['b'], verdict='SIM_QUALIFIED')])

    def test_policy(self):
        a, b = self.training('1'), self.training('2')
        policy = fit([a, b])
        choices = {'c1': ['a'], 'c2': ['b']}
        self.assertEqual(rank(choices, policy, 'v1', 'step', 'new')[0], ['c2', 'c1'])
        self.assertEqual(rank(choices, policy, 'v2', 'step', 'new')[1], 'STALE_POLICY')
        unknown = dict(choices, c3=['unknown'])
        self.assertEqual(rank(unknown, policy, 'v1', 'step', 'new')[0], list(unknown))
        for family, mesh in [('step', '1'), ('slot', 'new')]:
            with self.assertRaises(ValueError):
                rank(choices, policy, 'v1', family, mesh)
        self.assertEqual(rank(choices, policy, 'v1', 'slot', 'new', held_out=False)[1], 'MATCH')
        self.assertEqual(rank(choices, policy, 'v1', 'slot', '1', held_out=False)[1], 'TRAINING_MESH')
        with self.assertRaises(ValueError):
            rank(choices, dict(policy, nc='inject'), 'v1', 'step', 'new')
        for invalid in [a, dict(b, split='regression'), dict(b, complete=False),
                        dict(b, engine='v2'), dict(b, snapshot='other')]:
            with self.assertRaises(ValueError):
                fit([a, invalid])

    def test_comparison(self):
        a = dict(self.training('1'), policy='baseline', split='holdout',
                 decision='SIM_QUALIFIED', cycle_s=20, chosen='b', base={},
                 budget=2, order=['a', 'b'])
        b = dict(a, policy='shadow', ranking='MATCH', trials=a['trials'][1:], order=['b', 'a'])
        self.assertEqual(compare([(a, b)]), 'REVIEW')
        self.assertEqual(compare([(a, dict(b, cycle_s=21))]), 'REGRESSION')
        self.assertEqual(compare([(a, dict(b, decision='PROGRESS'))]), 'REGRESSION')
        self.assertEqual(compare([(a, dict(b, trials=a['trials'], order=a['order']))]), 'NO_GAIN')
        for pairs in [[], [(a, b), (a, b)], [(a, dict(b, snapshot='x'))],
                      [(a, dict(b, budget=3))], [(a, dict(b, order=['b', 'wrong']))],
                      [(a, dict(b, cycle_s=float('nan')))], [(a, dict(b, complete=False))]]:
            with self.assertRaises(ValueError):
                compare(pairs)


class RegressionTests(unittest.TestCase):
    def test_pre_change_control_set(self):
        self.assertEqual(len(set(CASES)), 11)
        self.assertEqual(set(CASES), set(GOLDEN['cases']))
        failed = {k for k, v in GOLDEN['cases'].items() if not v['qualified']}
        self.assertEqual(failed, {'impeller', 'yoke'})
        self.assertEqual(GOLDEN['cases']['impeller']['sweep']['blocked'], 336)

    def test_different_project_projection_is_rejected(self):
        with self.assertRaises(ValueError):
            freeze(__file__, dict(SRC, code='G0 Z26\nM30\n'), CONFIG)
        with self.assertRaises(ValueError):
            freeze(__file__, dict(SRC, setup=dict(SETUP, pitch=.25)), CONFIG)

    def test_untrusted_native_setup_does_not_enter_replay(self):
        def axis(op, **p):
            if op == 'load':
                return dict(p, custom=False)
            if op == 'rest_scope':
                return dict(end_line=2, home=[0, 0, 25, 0, 0])
            self.assertEqual(op, 'rest_auto')
            self.assertEqual(p['hl_directions'], [0])
            return dict(tool=1, setup=dict(SETUP, tools=[dict(TOOL, shank=4)]))
        with self.assertRaisesRegex(ValueError, 'assembly changed'):
            plan(axis, SRC, REST)
