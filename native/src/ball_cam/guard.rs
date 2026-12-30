//! Conservative continuous sweeps against a triangle shell.
//! A successful test requires a separating plane. An inconclusive test
//! subdivides the motion or rejects it, never granting clearance by sampling.
use super::{BallIndex, Node};
use crate::{
    machine,
    program::{Motion, Tool},
};
use glam::{DVec3 as V, Vec3};
use rayon::prelude::*;
use serde_json::{json, Value};
#[derive(Clone, Copy)]
struct Pose {
    p: V,
    a: f64,
    c: f64,
}
impl From<[f64; 5]> for Pose {
    fn from([x, y, z, a, c]: [f64; 5]) -> Self {
        Self {
            p: V::new(x, y, z),
            a: a.to_radians(),
            c: c.to_radians(),
        }
    }
}
impl From<crate::program::Point> for Pose {
    fn from(q: crate::program::Point) -> Self {
        Self {
            p: q.pos.as_dvec3(),
            a: (q.a as f64).to_radians(),
            c: (q.c as f64).to_radians(),
        }
    }
}
impl Pose {
    fn axis(self) -> V {
        let (s, z) = self.a.sin_cos();
        let (x, y) = self.c.sin_cos();
        V::new(s * x, s * y, z)
    }
}
#[derive(Clone, Copy)]
struct Body {
    lo: f64,
    hi: f64,
    r_lo: f64,
    r_hi: f64,
    round: bool,
}
impl Body {
    fn ball(r: f64, flute: f64) -> Self {
        Self {
            lo: r,
            hi: flute,
            r_lo: r,
            r_hi: r,
            round: true,
        }
    }
    fn cylinder(lo: f64, hi: f64, radius: f64) -> Self {
        Self {
            lo,
            hi,
            r_lo: radius,
            r_hi: radius,
            round: false,
        }
    }
    fn frustum(lo: f64, hi: f64, r_lo: f64, r_hi: f64) -> Self {
        Self {
            lo,
            hi,
            r_lo,
            r_hi,
            round: false,
        }
    }
}
struct Hull {
    caps: [V; 4],
    axis: [V; 2],
    disk: [f64; 2],
    pad: f64,
    lo: V,
    hi: V,
}
impl Hull {
    fn new(a: Pose, b: Pose, body: Body, gap: f64) -> Self {
        let (n, m) = (a.axis(), b.axis());
        let caps = [
            a.p + n * body.lo,
            a.p + n * body.hi,
            b.p + m * body.lo,
            b.p + m * body.hi,
        ];
        let max_r = body.r_lo.max(body.r_hi);
        // Each body point is a linear translation plus two rotations. Its
        // maximum second derivative is bounded by R (|dA|+|dC|)^2. For
        // interpolation on [0,1] its chord deviates by at most M/8.
        let turn = (b.a - a.a).abs() + (b.c - a.c).abs();
        let err = (body.hi + max_r) * turn * turn / 8.;
        let r = V::splat(max_r + gap + err + 1e-8);
        Self {
            caps,
            axis: [n, m],
            disk: if body.round {
                [0., 0.]
            } else {
                [body.r_lo, body.r_hi]
            },
            pad: gap + err + 1e-8 + if body.round { body.r_lo } else { 0. },
            lo: caps.into_iter().fold(V::INFINITY, V::min) - r,
            hi: caps.into_iter().fold(V::NEG_INFINITY, V::max) + r,
        }
    }
    // Support point minimizing projection onto d, excluding spherical pad.
    #[inline]
    fn support(&self, d: V) -> V {
        if self.disk[0] == 0. && self.disk[1] == 0. {
            let mut best = self.caps[0].dot(d);
            let mut found = self.caps[0];
            for &p in &self.caps[1..] {
                let h = p.dot(d);
                if h < best {
                    best = h;
                    found = p;
                }
            }
            return found;
        }
        let mut best = f64::INFINITY;
        let mut found = V::ZERO;
        let same_axis = self.axis[0] == self.axis[1];
        let perp0 = self.axis[0]
            .cross(d.cross(self.axis[0]))
            .normalize_or_zero();
        for i in 0..2 {
            let perp = if i == 0 || same_axis {
                perp0
            } else {
                self.axis[1]
                    .cross(d.cross(self.axis[1]))
                    .normalize_or_zero()
            };
            for j in 0..2 {
                let mut p = self.caps[2 * i + j];
                if self.disk[j] > 0. {
                    p -= perp * self.disk[j];
                }
                let h = p.dot(d);
                if h < best {
                    best = h;
                    found = p;
                }
            }
        }
        found
    }
    fn separated(&self, f: [V; 3]) -> bool {
        let [a, b, c] = f;
        let f_lo = a.min(b).min(c);
        let f_hi = a.max(b).max(c);
        if self.lo.cmpgt(f_hi).any() || self.hi.cmplt(f_lo).any() {
            return true;
        }
        let support = |d: V| {
            let mut t = a;
            if d.dot(b) > d.dot(t) {
                t = b
            }
            if d.dot(c) > d.dot(t) {
                t = c
            }
            self.support(d) - t
        };
        let apart = |w: V, d: V| w.dot(d) > self.pad * d.length();
        let n = (b - a).cross(c - a);
        if apart(support(n), n) || apart(support(-n), -n) {
            return true;
        }
        // Gilbert search on the Minkowski difference. Closest simplex
        // features only propose directions; the support plane proves each.
        let mut pts = [V::ZERO; 3];
        let mut len = 0;
        let mut d = (self.caps[0] + self.caps[2]) * 0.5 - a;
        if d == V::ZERO {
            d = V::Z
        }
        for _ in 0..22 {
            let p = support(d);
            if apart(p, d) {
                return true;
            }
            if pts[..len].contains(&p) {
                return false;
            }
            let mut next = [p, V::ZERO, V::ZERO];
            let mut count = 1;
            d = p;
            for i in 0..len {
                let u = pts[i] - p;
                let t = (-p.dot(u) / u.length_squared()).clamp(0., 1.);
                let e = p + u * t;
                if e.length_squared() < d.length_squared() {
                    d = e;
                    next[1] = pts[i];
                    count = 2;
                }
                for j in 0..i {
                    let v = pts[j] - p;
                    let normal = u.cross(v);
                    let den = normal.length_squared();
                    if den <= 1e-24 {
                        continue;
                    }
                    let s = v.cross(p).dot(normal) / den;
                    let t = p.cross(u).dot(normal) / den;
                    if s >= 0. && t >= 0. && s + t <= 1. {
                        let q = normal * (normal.dot(p) / den);
                        if q.length_squared() < d.length_squared() {
                            d = q;
                            next = [p, pts[i], pts[j]];
                            count = 3;
                        }
                    }
                }
            }
            if d.length_squared() <= self.pad * self.pad {
                return false;
            }
            len = count;
            pts = next;
        }
        false
    }
    fn clear(&self, node: &Node, faces: &[[Vec3; 3]]) -> bool {
        if self.lo.cmpgt(node.hi).any() || self.hi.cmplt(node.lo).any() {
            return true;
        }
        if let Some(children) = &node.children {
            children.iter().all(|child| self.clear(child, faces))
        } else {
            faces[node.range.clone()]
                .iter()
                .all(|f| self.separated(f.map(|v| v.as_dvec3())))
        }
    }
}
fn guard(idx: &BallIndex, a: Pose, b: Pose, body: Body, gap: f64) -> bool {
    fn check(idx: &BallIndex, a: Pose, b: Pose, body: Body, gap: f64, remaining: usize) -> bool {
        let turn = (a.a - b.a).abs() + (a.c - b.c).abs();
        if turn < 0.5 {
            let hull = Hull::new(a, b, body, gap);
            if hull.lo.z > idx.root.hi.z
                || hull.support(V::Z).z - hull.pad > idx.root.hi.z
                || hull.clear(&idx.root, &idx.faces)
            {
                return true;
            }
        }
        if remaining == 0 || turn < 1e-10 {
            return false;
        }
        let m = Pose {
            p: (a.p + b.p) * 0.5,
            a: (a.a + b.a) * 0.5,
            c: (a.c + b.c) * 0.5,
        };
        check(idx, a, m, body, gap, remaining - 1) && check(idx, m, b, body, gap, remaining - 1)
    }
    check(idx, a, b, body, gap, 10)
}
fn bodies(t: &Tool) -> smallvec::SmallVec<[(Body, &'static str); 8]> {
    let r = t.diameter as f64 / 2.;
    let l = t.length as f64;
    let f = t.flute as f64;
    let shank_r = t.max_shank() as f64 / 2.;
    let mut out = smallvec::SmallVec::new();
    if t.taper > 0. {
        let alpha = (t.taper as f64).to_radians();
        let r_flute = t.radius_at(t.flute) as f64;
        if t.ball {
            out.push((Body::ball(r, r), "刀刃"));
            let zt = r * (1. - alpha.sin());
            let rt = r * alpha.cos();
            if f > zt {
                out.push((Body::frustum(zt, f, rt, r_flute), "刀刃"));
            }
        } else {
            out.push((Body::frustum(0., f, r, r_flute), "刀刃"));
        }
        if l > f {
            if t.is_micro() {
                // The 5 mm shank starts at the flute shoulder, not at gauge length.
                out.push((Body::cylinder(f, l, shank_r), "刀杆"));
            } else {
                let r_top = t.radius_at(t.length) as f64;
                out.push((Body::frustum(f, l, r_flute, r_top.max(shank_r)), "刀杆"));
            }
        }
    } else {
        out.push((
            if t.ball {
                Body::ball(r, f)
            } else {
                Body::cylinder(0., f, r)
            },
            "刀刃",
        ));
        if l > f {
            if shank_r > r + 1e-6 {
                let tr = (shank_r - r).min(l - f);
                if tr > 1e-6 {
                    out.push((Body::frustum(f, f + tr, r, shank_r), "刀杆"));
                }
                if l > f + tr {
                    out.push((Body::cylinder(f + tr, l, shank_r), "刀杆"));
                }
            } else {
                out.push((Body::cylinder(f, l, r), "刀杆"));
            }
        }
    }
    out.push((Body::cylinder(l, l + 14., t.holder as f64 / 2.), "刀柄"));
    out.push((Body::cylinder(l + 3., l + 12., 29.), "主轴鼻端"));
    out.push((Body::cylinder(l + 12., l + 250., 47.), "主轴及冷却管"));
    out.push((
        Body::cylinder(
            l + machine::HEAD_BOTTOM as f64,
            l + 216.,
            machine::HEAD_RADIUS as f64,
        ),
        "主轴箱",
    ));
    out
}
pub(crate) fn min_gap(t: &Tool, gap: f64) -> f64 {
    if t.is_micro() {
        gap.max(0.002)
    } else {
        gap
    }
}
pub(crate) fn pose_clear(idx: &BallIndex, p: [f64; 5], t: &Tool, gap: f64) -> bool {
    let pose = Pose::from(p);
    bodies(t)
        .into_iter()
        .all(|(body, _)| guard(idx, pose, pose, body, min_gap(t, gap)))
}
pub(crate) fn segment_clear(idx: &BallIndex, a: [f64; 5], b: [f64; 5], t: &Tool, gap: f64) -> bool {
    let pa = Pose::from(a);
    let pb = Pose::from(b);
    bodies(t)
        .into_iter()
        .all(|(body, _)| guard(idx, pa, pb, body, min_gap(t, gap)))
}
pub(crate) fn collision(idx: &BallIndex, m: &Motion, t: &Tool, gap: f64) -> Option<&'static str> {
    let a = Pose::from(m.from);
    let b = Pose::from(m.to);
    bodies(t)
        .into_iter()
        .find_map(|(body, name)| (!guard(idx, a, b, body, min_gap(t, gap))).then_some(name))
}
pub(crate) fn audit(
    sim: &crate::sim::Simulation,
    target: &crate::cam::Target,
    from: usize,
    gap: f64,
) -> Result<Value, String> {
    if target.facets.is_empty() || !(0.0..=2.).contains(&gap) {
        return Err("需要三维目标与有效间隙".into());
    }
    let idx = BallIndex::build(&target.facets);
    let moves = &sim.program.moves;
    let first = moves.partition_point(|m| m.line < from);
    if first == moves.len() || sim.program.flip.is_some_and(|k| first <= k) {
        return Err("请选取翻面后的有效行号".into());
    }
    let tail = || moves.range(first..moves.len());
    let gap = tail().fold(gap, |g, m| min_gap(&sim.setup.tools[m.tool], g));
    // A cut already inside a shell cannot be certified by boundary checks.
    if moves[first].from.pos.z < 3. || moves[first].from.a != 0. {
        return Err("须从 A0 安全退刀位置开始检查".into());
    }
    let tool_bodies: Vec<_> = sim.setup.tools.iter().map(bodies).collect();
    let rows: Vec<_> = (first..moves.len())
        .into_par_iter()
        .map(|i| &moves[i])
        .filter_map(|m| {
            let a = Pose::from(m.from);
            let b = Pose::from(m.to);
            tool_bodies[m.tool]
                .iter()
                .find_map(|&(body, name)| (!guard(&idx, a, b, body, gap)).then_some(name))
                .map(|name| (m.line, sim.setup.tools[m.tool].id, name))
        })
        .collect();
    Ok(
        json!({"moves":tail().len(),"margin_mm":gap,"blocked":rows.len(),"first":rows.first(),"passed":rows.is_empty(),
        "rotary":tail().filter(|m|m.from.a!=m.to.a||m.from.c!=m.to.c).count()}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    use glam::vec3;
    fn tip(x: f64, a: f64, c: f64) -> Pose {
        Pose::from([x, 0., 0., a, c])
    }
    fn wall(x: f32, y: f32, z: f32) -> BallIndex {
        BallIndex::build(&[[
            vec3(x - 0.025, y, z - 0.025),
            vec3(x + 0.025, y, z - 0.025),
            vec3(x, y, z + 0.025),
        ]])
    }
    #[test]
    fn translation_and_unwrapped_rotation_do_not_skip_thin_ribs() {
        let tool = Body::ball(0.5, 20.);
        let plate = wall(0.123, 0., 5.);
        assert!(guard(
            &plate,
            tip(-5., 0., 0.),
            tip(-1., 0., 0.),
            tool,
            0.001
        ));
        assert!(!guard(
            &plate,
            tip(-5., 0., 0.),
            tip(5., 0., 0.),
            tool,
            0.001
        ));
        let angle = wall(5., 0., 8.660254);
        assert!(guard(
            &angle,
            tip(0., 30., 0.),
            tip(0., 30., 30.),
            tool,
            0.001
        ));
        assert!(!guard(
            &angle,
            tip(0., 30., 0.),
            tip(0., 30., 360.),
            tool,
            0.001
        ));
        assert!(!guard(
            &angle,
            tip(0., 30., 0.),
            tip(0., 30., 180.),
            tool,
            0.001
        ));
    }
    #[test]
    fn holder_and_cutting_ball_are_checked_separately() {
        let obstacle = wall(4.5, 0., 15.);
        let p = tip(0., 0., 0.);
        assert!(guard(&obstacle, p, p, Body::ball(1., 14.), 0.01));
        assert!(!guard(&obstacle, p, p, Body::cylinder(14., 28., 5.), 0.01));
        assert!(guard(&obstacle, p, p, Body::cylinder(16., 28., 5.), 0.01));
        assert!(guard(
            &wall(0., 0., -0.04),
            p,
            p,
            Body::ball(1., 14.),
            0.003
        ));
        assert!(!guard(
            &wall(0., 0., -0.04),
            p,
            p,
            Body::ball(1., 14.),
            0.02
        ));
    }
}
