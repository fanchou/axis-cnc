//! Mesh tolerance diagnostic. Intersect each expanded triangle separately,
//! then merge only overlapping spans. Convexity holds per triangle, not per
//! model. Taking the global minimum and maximum would hide channels and gaps.
use super::{BallIndex, Node, Ray};
use glam::{DVec3, Vec3};

impl Node {
    fn collect_band(&self, faces: &[[Vec3; 3]], rays: &[Ray; 2], out: &mut Vec<(f64, f64)>) {
        let p = rays[0].p;
        let r = rays[0].radius;
        if p.x < self.lo.x - r || p.x > self.hi.x + r || p.y < self.lo.y - r || p.y > self.hi.y + r
        {
            return;
        }
        if let Some(children) = &self.children {
            for child in children {
                child.collect_band(faces, rays, out)
            }
            return;
        }
        for face in &faces[self.range.clone()] {
            let points = face.map(|q| q.as_dvec3() - p);
            let mut hi = f64::NEG_INFINITY;
            rays[0].hit(points, &mut hi);
            if !hi.is_finite() {
                continue;
            }
            let mut reverse = f64::NEG_INFINITY;
            rays[1].hit(points, &mut reverse);
            if reverse.is_finite() && -reverse <= hi {
                out.push((-reverse, hi))
            }
        }
    }
}
impl BallIndex {
    pub(crate) fn band(&self, x: f64, y: f64, radius: f64) -> Vec<(f64, f64)> {
        let mut out = Vec::new();
        let rays = [DVec3::Z, DVec3::NEG_Z].map(|axis| Ray {
            p: DVec3::new(x, y, 0.),
            axis,
            inverse: axis.recip(),
            radius,
        });
        self.root.collect_band(&self.faces, &rays, &mut out);
        out.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let mut merged: Vec<(f64, f64)> = Vec::new();
        for (a, b) in out {
            if let Some(last) = merged.last_mut().filter(|p| p.1 >= a) {
                last.1 = last.1.max(b)
            } else {
                merged.push((a, b))
            }
        }
        merged
    }
}
