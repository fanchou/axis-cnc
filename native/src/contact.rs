//! Continuous vertical drop-cutter bounds for the ball finishing pass.
//! The forbidden sphere centres are the Minkowski sum of a triangle and
//! a ball. Any upward supporting plane of this convex body bounds it over
//! an entire linear G1 interval, including the space between the endpoints.
use glam::{DVec2, DVec3, Vec3};
use rayon::prelude::*;

#[derive(Clone, Copy)]
struct Facet {
    p: [DVec3; 3],
    min: DVec3,
    max: DVec3,
    normal: DVec3,
}
impl Facet {
    fn new(points: [Vec3; 3]) -> Self {
        // Finishing strokes run along Y. Use local X along the stroke.
        let [a, b, c] = points.map(|p| Vec3::new(p.y, p.x, p.z).as_dvec3());
        let mut normal = (b - a).cross(c - a).normalize_or_zero();
        if normal.z < 0. {
            normal = -normal;
        }
        Self {
            p: [a, b, c],
            min: a.min(b).min(c),
            max: a.max(b).max(c),
            normal,
        }
    }
    fn contact(&self, q: DVec2, r: f64) -> Option<DVec3> {
        let [a, b, c] = self.p;
        let normal = self.normal;
        if normal.z > 1e-8 {
            let hit = q - r * normal.truncate();
            let det = (b - a).truncate().perp_dot((c - a).truncate());
            let u = (hit - a.truncate()).perp_dot((c - a).truncate()) / det;
            let v = (b - a).truncate().perp_dot(hit - a.truncate()) / det;
            if u >= 0. && v >= 0. && u + v <= 1. {
                return Some(normal);
            }
        }
        // Maximise z(t) + sqrt(R² - d(t)²) on each edge, including
        // endpoint contacts and edges parallel to the spindle.
        let mut z = f64::NEG_INFINITY;
        let mut best = None;
        for (a, b) in [(a, b), (b, c), (c, a)] {
            let d = b - a;
            let v = d.truncate();
            let off = q - a.truncate();
            let l2 = v.length_squared();
            let t = if l2 < 1e-18 {
                if d.z > 0. {
                    1.
                } else {
                    0.
                }
            } else {
                let u = off.dot(v) / l2;
                let sq = r * r - (off - u * v).length_squared();
                if sq <= 0. {
                    continue;
                }
                (u + d.z * (sq / (l2 * d.length_squared())).sqrt()).clamp(0., 1.)
            };
            let delta = off - t * v;
            let sq = r * r - delta.length_squared();
            if sq <= 0. {
                continue;
            }
            let h = sq.sqrt();
            let center_z = a.z + d.z * t + h;
            if center_z > z {
                best = Some(delta.extend(h) / r);
                z = center_z;
            }
        }
        best
    }
    fn bound(&self, q: DVec2, half: f64, r: f64, tool: f64) -> Option<(f64, f64)> {
        let d = (q - q.clamp(self.min.truncate(), self.max.truncate())).abs();
        let dist = (d.x - half).max(0.).powi(2) + d.y * d.y;
        if dist > r * r {
            return None;
        }
        // This horizontal upper bound also covers grazing contacts where
        // the projected triangle does not extend to the segment midpoint.
        let cap = self.max.z + (r * r - dist).sqrt() - tool;
        let mut result = (cap, cap);
        let contact = self.contact(q, r);
        if contact.is_none() {
            // A corner of the XY bounding box can be much nearer than the
            // actual triangle. Separate along the nearest projected edge.
            let [a, b, c] = self.p.map(|p| p.truncate());
            for (a, b) in [(a, b), (b, c), (c, a)] {
                let v = b - a;
                let t = ((q - a).dot(v) / v.length_squared().max(1e-24)).clamp(0., 1.);
                let u = (q - a - t * v).normalize_or_zero();
                let gap = self
                    .p
                    .into_iter()
                    .map(|p| u.dot(q - p.truncate()))
                    .fold(f64::INFINITY, f64::min)
                    - half * u.x.abs();
                if gap > r {
                    return None;
                }
                if gap > 0. {
                    let h = self.max.z + (r * r - gap * gap).sqrt() - tool;
                    if h < result.0 {
                        result = (h, h);
                    }
                }
            }
        }
        for n in [contact, Some(self.normal)]
            .into_iter()
            .flatten()
            .filter(|v| v.z > 1e-8)
        {
            let h = self
                .p
                .into_iter()
                .map(|p| n.dot(p - q.extend(0.)))
                .fold(f64::NEG_INFINITY, f64::max);
            let mid = (h + r) / n.z - tool;
            let shift = half * n.x / n.z;
            if mid + shift.abs() <= result.0.max(result.1) + 1e-8 {
                result = (mid + shift, mid - shift);
            }
        }
        Some(result)
    }
}

/// Bin expanded triangles by raster row. The memory budget is checked before
/// allocating the index, independent of the STL facet count and aspect ratio.
pub(crate) fn protect(
    tris: &[[Vec3; 3]],
    grid: &crate::stock::Stock,
    rows: &[usize],
    paths: &mut [Vec<(f32, f32)>],
    tool: f32,
) -> Result<(), String> {
    let dy = f64::from(grid.step.x);
    let dx = f64::from(grid.step.y);
    let y0 = f64::from(grid.origin.x) + 0.5 * dy;
    let x0 = f64::from(grid.origin.y) + 0.5 * dx;
    let lines: Vec<_> = rows.iter().map(|&j| y0 + j as f64 * dy).collect();
    protect_lines(tris, &lines, x0, dx, paths, tool, 0.0002)
}

/// In the indexed tool frame, X specifies the stroke and Y moves along it.
/// Each pair contains the protected tip and a caller-owned stock height.
pub(crate) fn protect_lines(
    tris: &[[Vec3; 3]],
    rows: &[f64],
    x0: f64,
    dx: f64,
    paths: &mut [Vec<(f32, f32)>],
    tool: f32,
    pad: f64,
) -> Result<(), String> {
    let r = f64::from(tool) + pad;
    let last = paths[0].len() - 1;
    let mut bins = vec![Vec::<(u32, u32, u32)>::new(); rows.len()];
    let mut pairs = 0;
    let mut work = 0;
    for (i, &tri) in tris.iter().enumerate() {
        let f = Facet::new(tri);
        let begin = rows.partition_point(|&y| y < f.min.y - r);
        let end = rows.partition_point(|&y| y <= f.max.y + r);
        let a = (((f.min.x - r - x0) / dx).ceil() as isize - 1).max(0) as usize;
        let b = ((((f.max.x + r - x0) / dx).floor() as isize + 1).max(0) as usize).min(last);
        if a >= b {
            continue;
        }
        pairs += end - begin;
        work += (end - begin) * (b - a);
        if pairs > 6_000_000 || work > 180_000_000 {
            return Err("精加工三角面接触计算超过预算，请简化网格或增大行距".into());
        }
        for items in &mut bins[begin..end] {
            items.push((i as u32, a as u32, b as u32));
        }
    }
    paths.par_iter_mut().enumerate().for_each(|(j, row)| {
        for &(idx, start, end) in &bins[j] {
            let f = Facet::new(tris[idx as usize]);
            for i in start as usize..end as usize {
                if f.max.z + pad + 0.00001 <= f64::from(row[i].0.min(row[i + 1].0)) {
                    continue;
                }
                let q = DVec2::new(x0 + (i as f64 + 0.5) * dx, rows[j]);
                if let Some((a, b)) = f.bound(q, 0.5 * dx, r, f64::from(tool)) {
                    row[i].0 = row[i].0.max(a as f32);
                    row[i + 1].0 = row[i + 1].0.max(b as f32);
                }
            }
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn supporting_planes_cover_face_edge_vertex_and_vertical_contacts() {
        for tri in [
            [[0., 0., 0.], [1.2, 1., -0.8], [2., 0., -1.3]],
            [[0., 0., -4.], [0., 1., -1.], [0., 1., -4.]],
            [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
        ] {
            let f = Facet::new(tri.map(Vec3::from_array));
            for i in -10..21 {
                let q0 = DVec2::new(i as f64 / 8., 0.65);
                let plane = f.bound(q0, 0.13, 1.0002, 1.);
                for k in 0..=20 {
                    let t = k as f64 / 20.;
                    let q = q0 + DVec2::new(0.13 * (2. * t - 1.), 0.);
                    for a in 0..=16 {
                        for b in 0..=16 - a {
                            let p = (f.p[0] * a as f64
                                + f.p[1] * b as f64
                                + f.p[2] * (16 - a - b) as f64)
                                / 16.;
                            let d2 = p.truncate().distance_squared(q);
                            if d2 > 1. {
                                continue;
                            }
                            let (left, right) = plane.expect("silhouette falsely excluded");
                            assert!(
                                left * (1. - t) + right * t >= p.z + (1. - d2).sqrt() - 1. - 1e-10
                            );
                        }
                    }
                }
            }
        }
    }
}
