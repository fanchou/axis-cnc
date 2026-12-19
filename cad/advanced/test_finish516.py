"""Independent numerical checks for cutter compensation and edit bounds."""
import FreeCAD
import unittest
import numpy as np
from flank_envelope import edge_height,radial_limit
from finish516 import groove_envelope,key_slot,project
from plan_axis516 import patch


class Envelope(unittest.TestCase):
    def test_stationary_endpoint_vertical_and_miss(self):
        p=np.array([[-4,0],[.25,1],[3,2],[.75,0]],float)
        q=np.array([[4,8],[.25,2],[4,2],[2,0]],float)
        expected=[4+np.sqrt(2),2+np.sqrt(1-.25**2),-np.inf,np.sqrt(1-.75**2)]
        for a,b in ((p,q),(q,p)):
            np.testing.assert_allclose(edge_height(a,b,1.),expected,atol=1e-12)

    def test_interior_cut_edge_and_rotated_copy(self):
        # Highest point (x=0) is behind the tip. The maximum is at the
        # middle of the NEW edge at x=1, not on the three original edges.
        tri=np.array([[[0,0,10],[2,1,0],[2,-1,0]]],float)
        for angle in (0.,.4,2.7):
            c,s=np.cos(angle),np.sin(angle)
            t=tri@np.array([[c,s,0],[-s,c,0],[0,0,1]])
            h=radial_limit(t,np.array([angle]),[.2,1.,1.5],1.)
            np.testing.assert_allclose(h[:,0],[10.,6.,3.5],atol=1e-10)

    def test_include_tangent_only_at_cut_radius(self):
        # One wall contributes only a single tangent vertex at u == r.
        tri=np.array([[[1,0,0],[2,.1,0],[2,-.1,0]],
                      [[1,1,3],[2,2,0],[2,3,0]]],float)
        self.assertAlmostEqual(radial_limit(tri,np.array([0.]),[.9],1.)[0,0],3.)

    def test_both_walls_on_full_radial_interval(self):
        # Dense independent surface samples; check the disk at each radius,
        # including both cylindrical boundaries and sinusoidal extrema.
        theta=np.linspace(0,2*np.pi,39)
        tip=41.016
        lo,hi=groove_envelope(tip,theta,3.6,.014)
        u=3.6*np.sin(np.linspace(-np.pi/2,np.pi/2,1001))
        for w in np.linspace(tip,np.sqrt(48.**2-u**2),27):
            mid=-34.5+12*np.sin(3*(theta[:,None]+np.arctan2(u,w))+.25)
            dz=np.sqrt(np.maximum(0,3.6**2-u**2))
            self.assertGreater(float((lo[:,None]-dz-(mid-5)).min()),.0137)
            self.assertGreater(float(((mid+5)-hi[:,None]-dz).min()),.0137)
        with self.assertRaises(ValueError):
            groove_envelope(tip,theta,5.1,.014)

    def test_overlap_and_pocket_reuse(self):
        for k,t,d in [('gear',8,1.),('barrel',2,3.),('impeller',7,1.4)]:
            j=project(k)
            old=j['code']
            key_slot(j,k)
            self.assertEqual(j['setup']['tools'][t-1]['diameter'],d)
            back,front=j['code'].split('AXIS_FLIP_X')
            depth=j['setup']['height']*.5+.08
            for side,program in [('A',front),('B',back)]:
                i=program.index('(KEYWAY CORNERS '+side+')')
                self.assertIn(f'G1 Z{-depth:.6f} F27',program[i:])
            with self.assertRaises(AssertionError):
                patch(k,'G1 X1\n'+old,j['code'])


if __name__=='__main__':unittest.main()
