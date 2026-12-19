//! Optional fine passes. A through extrusion is rastered along its generators.
//! Other parts retain the requested primary tool axis and get two complementary
//! vertical finishing passes. Both strategies operate on the actual mesh.
use super::{BallIndex, Node, Ray};
use crate::cam::Target;
use glam::{DVec3, Vec3};
use rayon::prelude::*;
use std::fmt::Write;

const PAD: f64 = 0.00001;
const MAX_NODES: usize = 300_000;

impl Node {
    // The Minkowski sum of a triangle and a ball is convex. Two opposite
    // line queries on the SAME face bound the full interval along the chord.
    fn obstructs(&self, faces: &[[Vec3; 3]], rays: &[Ray; 2]) -> bool {
        if rays.iter().any(|r| self.upper(r) < 0.) {
            return false;
        }
        if let Some(children) = &self.children {
            return children.iter().any(|p| p.obstructs(faces, rays));
        }
        faces[self.range.clone()].iter().any(|f| {
            rays.iter().all(|ray| {
                let mut t = f64::NEG_INFINITY;
                ray.hit(f.map(|p| p.as_dvec3() - ray.p), &mut t);
                t >= 0.
            })
        })
    }
}
fn blocked(idx: &BallIndex, from: DVec3, to: DVec3, r: f64) -> bool {
    let dir = (to - from).normalize_or_zero();
    if dir == DVec3::ZERO {
        return false;
    }
    let rays = [(from, dir), (to, -dir)].map(|(p, axis)| Ray {
        p,
        axis,
        inverse: axis.recip(),
        radius: r,
    });
    idx.root.obstructs(&idx.faces, &rays)
}

// Require an actual prismatic shell: each non-end face has a constant
// section along the generator and spans the entire workpiece. An interior
// rib, cavity or shoulder must disable the shortcut.
pub(super) fn extrusion(t: &Target) -> Option<usize> {
    (0..2).find(|&k| {
        let h = t.size[k] * 0.5;
        let mut slope = false;
        let valid = t.facets.iter().all(|&[a, b, c]| {
            if [a, b, c].iter().any(|p| (p[k].abs() - h).abs() > 0.00001) {
                return false;
            }
            if a[k] == b[k] && b[k] == c[k] {
                return true;
            }
            let n = (b - a).cross(c - a).normalize_or_zero();
            slope |= n.z.abs() > 1e-5 && n[1 - k].abs() > 1e-5;
            n[k].abs() < 1e-7 && n != Vec3::ZERO
        });
        valid && slope
    })
}
fn xyz(k: usize, u: f64, v: f64, z: f64) -> DVec3 {
    if k == 0 {
        DVec3::new(u, v, z)
    } else {
        DVec3::new(v, u, z)
    }
}
fn size_limit(code: &str) -> Result<(), String> {
    if code.len() > crate::program::MAX_PROGRAM_BYTES - 256 {
        Err("精修刀路超出程序容量，请缩小加工范围或关闭精细扫面".into())
    } else {
        Ok(())
    }
}
pub(super) fn ruled(
    code: &mut String,
    t: &Target,
    index: &BallIndex,
    k: usize,
    r: f64,
    step: f64,
    tilt: f64,
) -> Result<(), String> {
    let span = f64::from(t.size[k]) * 0.5 + r + 1.;
    let w = f64::from(t.size[1 - k]);
    let n = (w / step.min(0.1)).ceil() as usize;
    if n == 0 || n > 30_000 {
        return Err("等截面精修行数超限".into());
    }
    let dy = w / n as f64;
    let row = |i: usize| xyz(k, 0., i as f64 * dy - w * 0.5, 0.);
    let heights: Vec<_> = (0..=n)
        .into_par_iter()
        .map(|i| index.contact(row(i), DVec3::Z, r + 0.0001))
        .collect();
    writeln!(
        code,
        "(RULED FINISH AXIS {} STEP {dy:.6})",
        if k == 0 { 'X' } else { 'Y' }
    )
    .unwrap();
    let mut count = 0usize;
    for (i, z) in heights.iter().enumerate() {
        let Some(z) = *z else { continue };
        if z >= r + 0.00009 || z - r < -f64::from(t.size.z) + 0.035 {
            continue;
        }
        let h0 = heights[i.saturating_sub(1)].unwrap_or(z);
        let h1 = heights[(i + 1).min(n)].unwrap_or(z);
        let center = row(i) + DVec3::Z * z;
        let mut a = (-(h1 - h0) / (2. * dy))
            .atan()
            .to_degrees()
            .clamp(-tilt, tilt);
        let c = if k == 0 || tilt == 0. { 0. } else { 90. };
        let mut axis = xyz(k, 0., a.to_radians().sin(), a.to_radians().cos());
        if index
            .contact(center, axis, r + 0.00004)
            .is_some_and(|h| h > 0.)
        {
            a = 0.;
            axis = DVec3::Z;
        }
        let tip = center - axis * r;
        let x = if count.is_multiple_of(2) { -span } else { span };
        let p = tip + xyz(k, x, 0., 0.);
        let q = tip - xyz(k, x, 0., 0.);
        // Outside both ends, entry and exit are clear of the stock.
        writeln!(code,"G0 X{:.6} Y{:.6} Z5 A{a:.5} C{c:.1}\nG1 Z{:.6} F180\nG1 X{:.6} Y{:.6} F420\nG1 Z5 F600",p.x,p.y,p.z,q.x,q.y).unwrap();
        count += 1;
        size_limit(code)?;
    }
    if count == 0 {
        return Err("没有可达的等截面精修行程".into());
    }
    Ok(())
}

fn bridge(idx: &BallIndex, r: f64, a: DVec3, b: DVec3, depth: u8, out: &mut Vec<DVec3>) -> bool {
    if (a.z - b.z).abs() > 0.3 {
        return false;
    }
    if !blocked(idx, a, b, r + 0.000002) {
        out.push(b);
        return true;
    }
    if depth == 0 {
        return false;
    }
    let mut mid = (a + b) * 0.5;
    mid.z = 0.;
    let Some(z) = idx.contact(mid, DVec3::Z, r + PAD) else {
        return false;
    };
    mid.z = z;
    bridge(idx, r, a, mid, depth - 1, out) && bridge(idx, r, mid, b, depth - 1, out)
}

pub(super) fn cross(
    code: &mut String,
    t: &Target,
    index: &BallIndex,
    r: f64,
) -> Result<(), String> {
    let dims = [t.size.x as f64, t.size.y as f64];
    let n = dims.map(|size| (size / 0.05).ceil() as usize + 1);
    if n.contains(&1) || n[0].saturating_mul(n[1]) > MAX_NODES {
        return Err("交叉精修超过 30 万个采样点，请关闭精细扫面，改用余料补切".into());
    }
    let step = [dims[0] / (n[0] - 1) as f64, dims[1] / (n[1] - 1) as f64];
    let points: Vec<_> = (0..n[0] * n[1])
        .into_par_iter()
        .map(|i| {
            let mut p = DVec3::new(
                (i % n[0]) as f64 * step[0] - dims[0] * 0.5,
                (i / n[0]) as f64 * step[1] - dims[1] * 0.5,
                0.,
            );
            p.z = index.contact(p, DVec3::Z, r + PAD)?;
            (p.z < r - 0.000001 && p.z - r > -f64::from(t.size.z) + 0.035).then_some(p)
        })
        .collect();
    if !points.iter().any(Option::is_some) {
        return Err("没有可达的交叉精修区域".into());
    }
    writeln!(
        code,
        "G0 Z25\nG0 A0 C0\n(CROSS FINISH X Y STEP {:.6} {:.6})",
        step[0], step[1]
    )
    .unwrap();
    for k in 0..2 {
        let mut emitted = 0usize;
        for j in 0..n[1 - k] {
            let mut last = None;
            let mut segment = Vec::new();
            for order in 0..n[k] {
                let i = if j % 2 == 0 { order } else { n[k] - 1 - order };
                let next = points[if k == 0 { j * n[0] + i } else { i * n[0] + j }];
                segment.clear();
                if let (Some(a), Some(b)) = (last, next) {
                    if bridge(index, r, a, b, 7, &mut segment) {
                        for q in &segment {
                            writeln!(code, "G1 X{:.6} Y{:.6} Z{:.6} F500", q.x, q.y, q.z - r)
                                .unwrap();
                        }
                        emitted += segment.len();
                        last = next;
                        continue;
                    }
                }
                if last.is_some() {
                    code.push_str("G1 Z5 F600\n")
                }
                if let Some(p) = next {
                    writeln!(code, "G0 X{:.6} Y{:.6}\nG1 Z{:.6} F140", p.x, p.y, p.z - r).unwrap();
                    emitted += 1;
                }
                last = next;
            }
            if last.is_some() {
                code.push_str("G1 Z5 F600\n")
            }
            if emitted > 350_000 {
                return Err("交叉精修细分超出预算".into());
            }
            size_limit(code)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::vec3;
    #[test]
    fn chord_checks_a_narrow_ridge_between_samples() {
        let idx = BallIndex::build(&[[vec3(0., -1., -1.), vec3(0., 1., -1.), vec3(0., 0., 0.)]]);
        let a = DVec3::new(-2., 0., 0.99);
        assert!(blocked(&idx, a, DVec3::new(2., 0., 0.99), 1.));
        assert!(!blocked(&idx, a, DVec3::new(-1., 0., 0.99), 1.));
        assert!(!blocked(&idx, a + DVec3::Z, DVec3::new(2., 0., 1.99), 1.));
    }
}
