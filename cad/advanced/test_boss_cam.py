"""Geometry and material regressions. Use the FreeCAD Python interpreter."""
import unittest
import numpy as np
import solid_cam as cam
from verify_axis513 import Replay, DLL as PREVIOUS, ROOT, read

RELEASE=ROOT/'build/AXIS-CNC-v5.14.0/cnc_engine.dll'
PLAN=cam.ROOT/'rocker'/'cam.json'


class BossTests(unittest.TestCase):
    def test_reference_program(self):
        # Probe the continuous sweeps rather than reading the 0.25 mm raster.
        job=read(PLAN)
        a=Replay(RELEASE if RELEASE.exists() else PREVIOUS)
        try:
            a(op='solid_cam',path=str(PLAN.with_name('rocker.stl')),setup=job['setup'],code=job['code'])
            v=a(op='verify')
            self.assertIsNone(v['alarm'])
            self.assertEqual(v['solid']['deep'],0)
            baseline=read(ROOT/'reports/axis513/boss/measurements.json')
            for r in baseline['results']:
                x,y=r['center']
                probes=[]
                for u in np.arange(16)*np.pi/8:
                    c,s=np.cos(u),np.sin(u)
                    for dr,z,n in [(0.,-10.6,[c,s,0.]),(1.4,-12.,[0.,0.,1.])]+[
                            (d,-10.9-d,[c,s,1.]) for d in np.arange(.015,1.1,.025)]:
                        probes.append([x+(r['r']+dr)*c,y+(r['r']+dr)*s,z,*n])
                values=a(op='normal_probes',points=probes)
                self.assertNotIn(None,values)
                self.assertLess(max(values),.05)
                self.assertGreater(min(values),-.02)
            tools=job['setup']['tools']
            self.assertEqual(tools[-1]['profile'],'v')
            self.assertIn('T5 M6',job['code'])
            self.assertIn('Z-10.90000',job['code'])
            self.assertEqual(len(job['boss_finish']),3)
        finally:
            a.close()

    def test_detect_axial_roots(self):
        tri,_=cam.mesh(PLAN.with_name('rocker.stl'))
        for angle in (0.,.738):
            c,s=np.cos(angle),np.sin(angle)
            moved=tri@np.array([[c,s,0],[-s,c,0],[0,0,1]])+[1.,-2.,-1.]
            roots=cam.boss_roots(moved)
            self.assertEqual(sorted(round(q['radius'],3) for q in roots),[15.,17.,22.])
            for r in roots:
                self.assertAlmostEqual(r['top'],-11.9,places=4)
                self.assertAlmostEqual(r['base'],-13.,places=4)
        # Changing only the Z scale invalidates the 45-degree angle.
        self.assertEqual(cam.boss_roots(tri*[1.,1.,1.2]),[])

    def test_no_blind_circular_pass(self):
        tri,_=cam.mesh(PLAN.with_name('rocker.stl'))
        roots=cam.boss_roots(tri)
        self.assertEqual(len(roots),3)
        r=roots[0]
        self.assertTrue(cam.root_clear(tri,r,4.))
        # The vertices of this crossing wall lie outside the swept annulus.
        x,y=r['x']+r['radius']+1.,r['y']
        obstacle=np.array([[[x,y-45.,-8.],[x,y+45.,-8.],[x,y+45.,-13.]]])
        self.assertFalse(cam.root_clear(np.concatenate([tri,obstacle]),r,4.))

    def test_same_tool_on_matching_top_bevel(self):
        tri,_=cam.mesh(PLAN.with_name('rocker.stl'))
        roots=cam.boss_roots(tri)
        self.assertEqual(sorted(q['rim']['top'] for q in roots),[-6.,-4.,0.])
        for root in roots:
            self.assertAlmostEqual(root['radius']-root['rim']['radius'],1.,places=4)
        job=read(PLAN)
        self.assertEqual(sum('rim_line' in q for q in job['boss_finish']),3)

    def test_import_roughs_profiles_and_checks_resolution(self):
        tri,_=cam.mesh(PLAN.with_name('rocker.stl'))
        roots=cam.boss_roots(tri)
        def generate(pitch):
            job={'code':'M30\n','setup':dict(precise_arcs=True,tools=[
                dict(id=1,diameter=6.,flute=29.)])}
            return cam.append_boss_finish(job,tri,roots,pitch,precut=True)
        good=generate(.25)
        self.assertEqual(len(good['boss_finish']),3)
        self.assertEqual(good['code'].count('G3 '),42)
        coarse=generate(.7)
        self.assertEqual(len(coarse['boss_skipped']),3)
        self.assertEqual(coarse['code'],'M30\n')
        self.assertEqual(len(coarse['setup']['tools']),1)


if __name__=='__main__':
    unittest.main()
