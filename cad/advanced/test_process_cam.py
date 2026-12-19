"""Off-catalogue OCCT solids. Only their exported meshes go to the planner."""
import FreeCAD as App
import Part
import json
from pathlib import Path
import tempfile
import unittest
import solid_cam as cam

V=App.Vector
def coupon(key):
    if key=='seat':
        shape=Part.makeBox(54,36,12,V(-27,-18,0))
        shape=shape.cut(Part.makeCylinder(10,3.5,V(0,0,0)))
        shape=shape.cut(Part.makeCylinder(6,14,V(0,0,-1)))
        for x in (-19,19):
            for y in (-11,11):
                shape=shape.cut(Part.makeCylinder(2.1,14,V(x,y,-1)))
                shape=shape.cut(Part.makeCylinder(3.8,2.3,V(x,y,9.7)))
        return shape
    if key=='saddle':
        block=Part.makeBox(46,34,16,V(-23,-17,0))
        return block.cut(Part.makeCylinder(18,48,V(-24,0,28),V(1,0,0)))
    if key=='step':
        body=Part.makeBox(48,38,14,V(-24,-19,0))
        body=body.cut(Part.makeBox(50,14,5,V(-25,-7,9)))
        body=body.cut(Part.makeBox(12,40,2.75,V(-6,-20,0)))
        return body
    raise KeyError(key)

def sample(key,folder):
    source=folder/(key+'.step')
    shape=coupon(key)
    assert len(shape.Solids)==1 and shape.isValid()
    shape.exportStep(str(source))
    info=cam.prepare_import(source,folder)
    (folder/'fit.json').write_text(json.dumps(info),encoding='utf8')
    return info

class Planning(unittest.TestCase):
    def test_blind_and_through_bores_without_file_name_hints(self):
        with tempfile.TemporaryDirectory() as tmp:
            d=Path(tmp)
            fit=sample('seat',d)
            self.assertIn('strategy',fit)
            guide=fit['strategy']
            self.assertAlmostEqual(guide['rear'],3.5,places=4)
            self.assertAlmostEqual(guide['bore_min'],4.2,places=3)
            self.assertGreater(guide['finish'],0)
            self.assertLess(guide['finish'],4.2)
            job=cam.auto_plan(d,guide['diameter'],guide['step'],guide['rear'],guide['pitch'],guide['finish'])
            self.assertEqual(job['code'].count('AXIS_FLIP_X'),1)
            self.assertIn('REST MILLING',job['code'])
            self.assertLessEqual(len(job['setup']['tools']),8)

    def test_open_steps_and_curved_trough_have_different_access(self):
        with tempfile.TemporaryDirectory() as tmp:
            d=Path(tmp)
            flat=sample('step',d)
            self.assertIn('strategy',flat)
            self.assertAlmostEqual(flat['strategy']['rear'],2.75)
            self.assertFalse(flat['strategy']['curved'])
            curved=sample('saddle',d)['strategy']
            self.assertTrue(curved['curved'])
            self.assertEqual(curved['rear'],0)
            self.assertIsNone(curved['bore_min'])
            self.assertEqual(curved['finish'],0)

    def test_precision_leaves_less_than_one_micron_radial_allowance(self):
        with tempfile.TemporaryDirectory() as tmp:
            d=Path(tmp)
            sample('step',d)
            job=cam.auto_plan(d,6.,2.,2.75,.125,precision=True)
            self.assertTrue(any('Y3.999' in s for s in job['code'].splitlines()))
            self.assertTrue(any('X2.999' in s for s in job['code'].splitlines()))

if __name__=='__main__':
    unittest.main()
