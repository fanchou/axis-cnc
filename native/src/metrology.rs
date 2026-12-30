//! Independent, directional replay of the programmed cutter envelopes.
#[cfg(test)]
use crate::program::Setup;
use crate::sim::Simulation;
use crate::{
    cam::Target,
    stock::{Column, Stock},
    sweep::{Span, Sweep},
};
use glam::Vec2;
use glam::{vec3, Vec3};
use rayon::prelude::*;
use serde_json::{json, Value};

const RANGE: f32 = 1.25;
const GRID_DIM: usize = 96;
#[derive(Clone, Copy)]
struct CellCut {
    idx: u32,
    min_z: f32,
    max_z: f32,
}
struct Replay<'a> {
    sim: &'a Simulation,
    cuts: std::borrow::Cow<'a, [Sweep]>,
    cells: Vec<Vec<CellCut>>,
    origin: Vec2,
    inv_cell: Vec2,
    gx: usize,
    gy: usize,
    preform: Vec<(glam::DVec3, f64)>,
}

fn flipped(v: Vec3) -> Vec3 {
    vec3(v.x, -v.y, -v.z)
}
/// All executed cutter envelopes in the final datum, including both endpoint
/// poses of rotary moves. Shared by local probes and the two side replays.
pub(crate) fn executed_cuts(sim: &Simulation) -> Vec<Sweep> {
    executed_range(sim, 0)
}
pub(crate) fn executed_range(sim: &Simulation, first: usize) -> Vec<Sweep> {
    let flip = sim.program.flip;
    let height = sim.setup.height;
    let tools = &sim.setup.tools;
    (first..sim.next)
        .into_par_iter()
        .map(|i| &sim.program.moves[i])
        .enumerate()
        .fold(Vec::new, |mut acc, (index, m)| {
            if !(1..=3).contains(&m.kind) || m.rpm <= 0. {
                return acc;
            }
            let tool = &tools[m.tool];
            let is_flipped = flip.is_some_and(|f| first + index < f);
            let mut add = |a, b| {
                let mut s = Sweep::cutter(a, b, tool);
                if is_flipped {
                    let shift = Vec3::NEG_Z * height;
                    s.start = flipped(s.start) + shift;
                    s.axis = flipped(s.axis);
                    s.delta = flipped(s.delta);
                    let (lo, hi) = (flipped(s.min) + shift, flipped(s.max) + shift);
                    s.min = lo.min(hi);
                    s.max = lo.max(hi);
                }
                if s.min.z <= 0. && s.max.z >= -height {
                    acc.push(s);
                }
            };
            add(m.from, m.to);
            if m.from.axis().distance_squared(m.to.axis()) > 1e-12 {
                add(m.from, m.from);
                add(m.to, m.to);
            }
            acc
        })
        .reduce(Vec::new, |mut a, b| {
            a.extend(b);
            a
        })
}
impl<'a> Replay<'a> {
    fn new(sim: &'a Simulation, original: Option<&[u8]>) -> Self {
        Self::with_cuts(sim, original, std::borrow::Cow::Owned(executed_cuts(sim)))
    }
    fn with_cuts(
        sim: &'a Simulation,
        original: Option<&[u8]>,
        cuts: std::borrow::Cow<'a, [Sweep]>,
    ) -> Self {
        let mut lo = Vec2::splat(f32::INFINITY);
        let mut hi = Vec2::splat(f32::NEG_INFINITY);
        for s in cuts.iter() {
            lo = lo.min(s.min.truncate());
            hi = hi.max(s.max.truncate());
        }
        let (gx, gy, origin, inv_cell, cells) = if cuts.is_empty() || !lo.x.is_finite() {
            (1, 1, Vec2::ZERO, Vec2::ONE, vec![Vec::new()])
        } else {
            let span = (hi - lo).max(Vec2::splat(1e-3));
            let gx = GRID_DIM;
            let gy = GRID_DIM;
            let inv_cell = Vec2::new(gx as f32 / span.x, gy as f32 / span.y);
            let mut counts = vec![0u32; gx * gy];
            for s in cuts.iter() {
                let a = ((s.min.truncate() - lo) * inv_cell).floor().as_ivec2();
                let b = ((s.max.truncate() - lo) * inv_cell).floor().as_ivec2();
                let x0 = a.x.clamp(0, gx as i32 - 1) as usize;
                let x1 = b.x.clamp(0, gx as i32 - 1) as usize;
                let y0 = a.y.clamp(0, gy as i32 - 1) as usize;
                let y1 = b.y.clamp(0, gy as i32 - 1) as usize;
                for y in y0..=y1 {
                    let row = y * gx;
                    for x in x0..=x1 {
                        counts[row + x] += 1;
                    }
                }
            }
            let mut cells: Vec<Vec<CellCut>> = counts
                .into_iter()
                .map(|n| Vec::with_capacity(n as usize))
                .collect();
            for (idx, s) in cuts.iter().enumerate() {
                let entry = CellCut {
                    idx: idx as u32,
                    min_z: s.min.z,
                    max_z: s.max.z,
                };
                let a = ((s.min.truncate() - lo) * inv_cell).floor().as_ivec2();
                let b = ((s.max.truncate() - lo) * inv_cell).floor().as_ivec2();
                let x0 = a.x.clamp(0, gx as i32 - 1) as usize;
                let x1 = b.x.clamp(0, gx as i32 - 1) as usize;
                let y0 = a.y.clamp(0, gy as i32 - 1) as usize;
                let y1 = b.y.clamp(0, gy as i32 - 1) as usize;
                for y in y0..=y1 {
                    let row = y * gx;
                    for x in x0..=x1 {
                        cells[row + x].push(entry);
                    }
                }
            }
            (gx, gy, lo, inv_cell, cells)
        };
        // Only the bundled convex rounded plate has a verified continuous
        // preform. Do not infer an external blank from the finished CAD.
        let mut preform = Vec::new();
        if crate::workpieces::is_plate(sim, original) {
            if let Ok(mesh) = Target::read(
                include_bytes!("../../cad/advanced/models/plate/preform.stl"),
                &sim.setup,
                sim.blank(),
            ) {
                for face in mesh.facets {
                    let [a, b, c] = face.map(|v| v.as_dvec3());
                    if let Some(normal) = (b - a).cross(c - a).try_normalize() {
                        preform.push((normal, normal.dot(a)));
                    }
                }
            }
        }
        Self {
            sim,
            cuts,
            cells,
            origin,
            inv_cell,
            gx,
            gy,
            preform,
        }
    }
    fn blank(&self, p: Vec3, n: Vec3) -> Option<Span> {
        let setup = &self.sim.setup;
        let extent = vec3(setup.width / 2., setup.depth / 2., setup.height);
        let mut lo = -RANGE;
        let mut hi = RANGE;
        for i in 0..3 {
            let upper = if i == 2 { 0. } else { extent[i] };
            if n[i].abs() < 1e-8 {
                if p[i] < -extent[i] || p[i] > upper {
                    return None;
                }
            } else {
                let a = (-extent[i] - p[i]) / n[i];
                let b = (upper - p[i]) / n[i];
                lo = lo.max(a.min(b));
                hi = hi.min(a.max(b));
            }
        }
        if setup.round {
            let q = p.truncate().as_dvec2();
            let v = n.truncate().as_dvec2();
            let d = v.length_squared();
            let r2 = (extent.x as f64).powi(2);
            if d > 1e-14 {
                let t = -q.dot(v) / d;
                let h2 = (r2 - (q + v * t).length_squared()) / d;
                if h2 < 0. {
                    return None;
                }
                lo = lo.max((t - h2.sqrt()) as f32);
                hi = hi.min((t + h2.sqrt()) as f32);
            } else if q.length_squared() > r2 {
                return None;
            }
        }
        if !self.preform.is_empty() {
            for &(plane, d) in &self.preform {
                let dist = d - plane.dot(p.as_dvec3());
                let slope = plane.dot(n.as_dvec3());
                if slope.abs() < 1e-12 {
                    if dist < -1e-7 {
                        return None;
                    }
                } else if slope > 0. {
                    hi = hi.min((dist / slope) as f32);
                } else {
                    lo = lo.max((dist / slope) as f32);
                }
            }
        } else if self.sim.custom {
            // No continuous boundary is known for a pre-sampled blank.
            // Only use probes whose entire footprint starts in full stock.
            let b = self.sim.blank();
            let xy = (p.truncate() - b.origin) / b.step;
            let e = n.truncate().abs() * RANGE / b.step;
            let a = (xy - e).as_uvec2();
            let c = (xy + e).as_uvec2();
            for y in a.y as usize..=(c.y as usize).min(b.rows - 1) {
                for x in a.x as usize..=(c.x as usize).min(b.cols - 1) {
                    if b.cell(x, y) != [Span::new(-setup.height, 0.)] {
                        return None;
                    }
                }
            }
        }
        (lo < hi).then_some(Span::new(lo, hi))
    }
    fn offset(&self, p: Vec3, n: Vec3) -> Option<f32> {
        let mut column = Column::new();
        column.push(self.blank(p, n)?);
        let u = n.any_orthonormal_vector();
        let v = n.cross(u);
        let local = |q: Vec3| vec3(q.dot(u), q.dot(v), q.dot(n));
        let half = n.abs() * RANGE + Vec3::splat(0.00005);
        let (lo, hi) = (p - half, p + half);
        let skip = |a: Vec3, b: Vec3| a.cmpgt(hi).any() || b.cmplt(lo).any();
        if !self.cuts.is_empty() {
            let ca = ((lo.truncate() - self.origin) * self.inv_cell)
                .floor()
                .as_ivec2();
            let cb = ((hi.truncate() - self.origin) * self.inv_cell)
                .floor()
                .as_ivec2();
            if cb.x >= 0 && cb.y >= 0 && ca.x < self.gx as i32 && ca.y < self.gy as i32 {
                let x0 = ca.x.clamp(0, self.gx as i32 - 1) as usize;
                let x1 = cb.x.clamp(0, self.gx as i32 - 1) as usize;
                let y0 = ca.y.clamp(0, self.gy as i32 - 1) as usize;
                let y1 = cb.y.clamp(0, self.gy as i32 - 1) as usize;
                let cuts = self.cuts.as_ref();
                for cy in y0..=y1 {
                    let row = cy * self.gx;
                    for cx in x0..=x1 {
                        for &cc in &self.cells[row + cx] {
                            if cc.max_z < lo.z || cc.min_z > hi.z {
                                continue;
                            }
                            let s = &cuts[cc.idx as usize];
                            if skip(s.min, s.max) {
                                continue;
                            }
                            let mut q = *s;
                            q.start = local(s.start - p);
                            q.delta = local(s.delta);
                            q.axis = local(s.axis).normalize();
                            let rev = q.axis.z < 0.;
                            if rev {
                                q.start.z *= -1.;
                                q.delta.z *= -1.;
                                q.axis.z *= -1.;
                            }
                            if let Some(mut cut) = q.intersect(Vec2::ZERO) {
                                if rev {
                                    cut = Span::new(-cut.hi, -cut.lo);
                                }
                                if cut.hi < -RANGE || cut.lo > RANGE {
                                    continue;
                                }
                                Stock::clip(&mut column, cut);
                                if column.is_empty() {
                                    return None;
                                }
                            }
                        }
                    }
                }
            }
        }
        column
            .iter()
            .filter(|q| q.hi < RANGE - 1e-5 && q.lo < q.hi)
            .map(|q| q.hi)
            .min_by(|a, b| a.abs().total_cmp(&b.abs()))
    }
}
type Face = [Vec3; 3];
/// Query an independent surface (e.g. STEP B-rep evaluated in FreeCAD).
/// Each row is [x,y,z,nx,ny,nz] in the final workpiece datum.
pub fn probes(sim: &Simulation, input: &Value, original: Option<&[u8]>) -> Result<Value, String> {
    let rows = input
        .as_array()
        .filter(|x| (1..=4096).contains(&x.len()))
        .ok_or("法向测点数量应在 1–4096 之间")?;
    let pts = rows
        .iter()
        .map(|v| {
            let [x, y, z, u, w, t]: [f32; 6] =
                serde_json::from_value(v.clone()).map_err(|_| "需要六个数值组成的法向测点")?;
            let p = vec3(x, y, z);
            if !p.is_finite() || p.abs().max_element() > 1000. {
                return Err("法向测点超出范围");
            }
            let n = vec3(u, w, t).try_normalize().ok_or("法向量无效")?;
            Ok((p, n))
        })
        .collect::<Result<Vec<_>, &str>>()?;
    let replay = Replay::new(sim, original);
    Ok(json!(pts
        .into_par_iter()
        .map(|(p, n)| replay.offset(p, n))
        .collect::<Vec<_>>()))
}
fn divide([a, b, c]: Face) -> [Face; 4] {
    let (ab, bc, ca) = ((a + b) * 0.5, (b + c) * 0.5, (a + c) * 0.5);
    [[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]]
}
fn normal([a, b, c]: Face) -> Vec3 {
    (b - a).cross(c - a)
}
fn center([a, b, c]: Face) -> Vec3 {
    (a + b + c) / 3.
}
/// Area-stratified surface probes followed by local triangle subdivision.
/// A bounded diagnostic, never a substitute for full-column inspection.
pub fn report(sim: &Simulation, target: &Target, original: Option<&[u8]>) -> Value {
    if sim.blocked.is_some() || sim.next != sim.program.moves.len() || target.facets.is_empty() {
        return Value::Null;
    }
    let mut volume = 0.;
    let mut area = 0.;
    let prefix: Vec<_> = target
        .facets
        .iter()
        .map(|&f| {
            let n = normal(f);
            volume += n.as_dvec3().dot(f[0].as_dvec3());
            area += n.length() as f64;
            area
        })
        .collect();
    if area <= 0. || volume == 0. {
        return Value::Null;
    }
    let sign = if volume > 0. { 1. } else { -1. };
    let replay = Replay::new(sim, original);
    let mut faces = Vec::new();
    let mut prev = None;
    for i in 0..768 {
        let t = area * (i as f64 + 0.5) / 768.;
        let k = prefix.partition_point(|&v| v < t);
        if Some(k) != prev {
            faces.push(target.facets[k]);
            prev = Some(k);
        }
    }
    let initial = faces.len();
    let mut readings = Vec::new();
    let mut skipped = 0;
    for level in 0..=3 {
        let mut samples: Vec<_> = faces
            .par_iter()
            .filter_map(|&f| {
                let n = normal(f).try_normalize()? * sign;
                let p = center(f);
                replay.offset(p, n).map(|d| (d, p, n, f))
            })
            .collect();
        skipped += faces.len() - samples.len();
        samples.sort_by(|a, b| b.0.abs().total_cmp(&a.0.abs()));
        if level < 3 {
            faces = samples
                .iter()
                .take(24)
                .flat_map(|&(_, _, _, f)| divide(f))
                .collect();
        }
        readings.extend(samples);
    }
    let lim = &sim.setup.tolerance;
    let worst = |k: f32| {
        readings
            .iter()
            .filter(|s| s.0 * k > 0.)
            .max_by(|a, b| (a.0 * k).total_cmp(&(b.0 * k)))
            .map(|s| json!({"signed_mm":s.0,"point":s.1.to_array(),"normal":s.2.to_array()}))
    };
    json!({"initial":initial,"measured":readings.len(),"unresolved":skipped,"range":RANGE,
        "local":(skipped+readings.len())-initial,
        "side":readings.iter().filter(|s|s.2.z.abs()<0.5).count(),
        "over":worst(-1.),"left":worst(1.),
        "excess":readings.iter().filter(|s| s.0>lim.left_mm).take(512)
            .map(|s| json!({"signed_mm":s.0,"point":s.1.to_array(),"normal":s.2.to_array()})).collect::<Vec<_>>(),
        "deep":readings.iter().filter(|s|s.0< -lim.over_mm).count(),
        "high":readings.iter().filter(|s|s.0>lim.left_mm).count()})
}

// Least-squares fit after translation to keep the normal equations well
// conditioned for small holes far from G54.
fn fit_circle(points: &[glam::DVec2]) -> Option<(glam::DVec2, f64, f64)> {
    use glam::{dvec2, DVec2};
    let origin = points.iter().copied().sum::<DVec2>() / points.len() as f64;
    let (mut xx, mut xy, mut yy, mut rhs) = (0., 0., 0., DVec2::ZERO);
    for &q in points {
        let p = q - origin;
        xx += p.x * p.x;
        xy += p.x * p.y;
        yy += p.y * p.y;
        rhs += p * p.length_squared() * 0.5;
    }
    let det = xx * yy - xy * xy;
    if det <= 1e-12 {
        return None;
    }
    let c = origin + dvec2(yy * rhs.x - xy * rhs.y, xx * rhs.y - xy * rhs.x) / det;
    let (mut lo, mut hi, mut total) = (f64::INFINITY, 0f64, 0.);
    for &p in points {
        let r = p.distance(c);
        lo = lo.min(r);
        hi = hi.max(r);
        total += r;
    }
    Some((c, total / points.len() as f64, hi - lo))
}

/// Follow directed lower edges of vertical CAD strips. Only unbroken,
/// inward-facing, full revolutions with a common upper and lower Z qualify.
pub(crate) fn bores_with_cuts(
    sim: &Simulation,
    target: &Target,
    stl: Option<&[u8]>,
    cuts: Option<&[Sweep]>,
) -> Value {
    use glam::{dvec2, DVec2};
    use std::collections::BTreeMap;
    let sign = target
        .facets
        .iter()
        .map(|&f| normal(f).as_dvec3().dot(f[0].as_dvec3()))
        .sum::<f64>()
        .signum();
    let bits = |v: f32| if v == 0. { 0 } else { v.to_bits() };
    let mut edges = BTreeMap::new();
    for &face in &target.facets {
        for i in 0..3 {
            let (a, b, c) = (face[i], face[(i + 1) % 3], face[(i + 2) % 3]);
            if a.z != b.z
                || c.z <= a.z + 0.1
                || (a.truncate() != c.truncate() && b.truncate() != c.truncate())
            {
                continue;
            }
            let key = |p: Vec3| (bits(a.z), bits(c.z), bits(p.x), bits(p.y));
            edges.insert(key(a), key(b));
        }
    }
    let mut features = Vec::new();
    let mut omitted = 0;
    while let Some((&start, _)) = edges.first_key_value() {
        let mut points = Vec::new();
        let mut current = start;
        while let Some(next) = edges.remove(&current) {
            points.push(dvec2(
                f32::from_bits(current.2) as f64,
                f32::from_bits(current.3) as f64,
            ));
            current = next;
            if current == start {
                break;
            }
        }
        if current != start || points.len() < 12 {
            continue;
        }
        let Some((center, r, form)) = fit_circle(&points) else {
            continue;
        };
        if form > 0.001 || r < 0.2 {
            continue;
        }
        let mut angle = 0.;
        let mut valid = true;
        for i in 0..points.len() {
            let p = points[i] - center;
            let q = points[(i + 1) % points.len()] - center;
            let a = -p.perp_dot(q).atan2(p.dot(q)) * sign;
            if !(0.0..=0.53).contains(&a) || r * (1. - (a * 0.5).cos()) > 0.01 {
                valid = false;
                break;
            }
            angle += a;
        }
        if !valid || (angle - std::f64::consts::TAU).abs() > 1e-4 {
            continue;
        }
        if features.len() == 48 {
            omitted += 1;
            continue;
        }
        features.push((center, r, f32::from_bits(start.0), f32::from_bits(start.1)));
    }
    if features.is_empty() {
        return json!({"features":[],"unresolved":0,"omitted":0,"high":0,"deep":0});
    }
    let replay = match cuts {
        Some(c) => Replay::with_cuts(sim, stl, std::borrow::Cow::Borrowed(c)),
        None => Replay::new(sim, stl),
    };
    let tol = &sim.setup.tolerance;
    let measured=features.par_iter().map(|&(c,r,lo,hi)|{
        let mut sections=Vec::new();
        let mut unresolved=0usize;
        let(mut high,mut deep)=(0usize,0usize);
        let(mut form,mut shift,mut diameter_error)=(0f64,0f64,0f64);
        for fraction in [0.15,0.5,0.85] {
            let z=lo+(hi-lo)*fraction;
            let mut actual=Vec::new();
            for k in 0..48 {
                let n=DVec2::from_angle(std::f64::consts::TAU*(k as f64+0.5)/48.);
                let p=(c+n*r).as_vec2().extend(z);
                if let Some(d)=replay.offset(p,-n.as_vec2().extend(0.)){
                    high+=usize::from(d>tol.left_mm);
                    deep+=usize::from(d< -tol.over_mm);
                    actual.push(c+n*(r-d as f64));
                }else{unresolved+=1;}
            }
            if actual.len()!=48 {continue;}
            let Some((center,radius,span))=fit_circle(&actual)else{unresolved+=48;continue;};
            let bias=2.*(radius-r);
            diameter_error=diameter_error.max(bias.abs());
            form=form.max(span);
            shift=shift.max(c.distance(center));
            sections.push(json!({"z":z,"center":center.to_array(),"diameter":2.*radius,"error":bias,"form_mm":span}));
        }
        json!({"nominal":2.*r,"xy":c.to_array(),"z":[lo,hi],"sections":sections,
            "diameter_error_mm":diameter_error,"form_mm":form,"center_offset_mm":shift,"unresolved":unresolved,"high":high,"deep":deep})
    }).collect::<Vec<_>>();
    let count = |k: &str| measured.iter().filter_map(|v| v[k].as_u64()).sum::<u64>();
    json!({"features":measured,"unresolved":count("unresolved"),"high":count("high"),"deep":count("deep"),"omitted":omitted})
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(nc: &str, ball: bool, pitch: f32, pts: &[(Vec3, Vec3, f32)]) {
        let mut s = Setup {
            width: 40.,
            depth: 40.,
            height: 14.,
            pitch,
            jaw: 0.,
            bonded: true,
            ..Setup::default()
        };
        s.tools[0].diameter = 4.;
        s.tools[0].ball = ball;
        let mut sim = Simulation::new(s, nc).unwrap();
        let state = sim.seek(f64::MAX);
        assert!(state.alarm.is_none(), "{:?}", state.alarm);
        let replay = Replay::new(&sim, None);
        for &(p, n, expected) in pts {
            let measured = replay.offset(p, n).unwrap();
            assert!(
                (measured - expected).abs() < 0.00002,
                "{measured} vs {expected}"
            );
        }
    }
    #[test]
    fn normal_check_resolves_ten_microns_independent_of_column_pitch() {
        for pitch in [0.5, 0.25, 0.125, 0.0625] {
            sample(
                "M3 S2000\nG0 Y-8\nG1 Z-3.99 F90\nG1 Y8 F200\nG0 Z25\nM30",
                false,
                pitch,
                &[
                    (vec3(0., 0., -4.), Vec3::Z, 0.01),
                    (vec3(1.99, 0., -2.), Vec3::NEG_X, -0.01),
                    (vec3(-2.01, 0., -2.), Vec3::X, 0.01),
                ],
            );
        }
    }
    #[test]
    fn flipped_and_tilted_normals_keep_sign() {
        sample(
            "M3 S2000\nG0 Y6\nG1 Z-3.99 F90\nG0 Z25\nM5\nAXIS_FLIP_X\nM30",
            false,
            0.25,
            &[(vec3(0., -6., -10.), Vec3::NEG_Z, 0.01)],
        );
        let n = vec3(-0.6, 0., 0.8);
        sample(
            "M3 S2000\nG1 Z-4 F90\nG0 Z25\nM30",
            true,
            0.25,
            &[(vec3(0., 0., -2.) - n * 2.01, n, 0.01)],
        );
    }
    #[test]
    fn ball_scallop_uses_real_pass_spacing() {
        let height = 2. - (4.0f32 - 0.25).sqrt();
        sample(
            "M3 S2000\nG0 X-0.5 Y-5\nG1 Z-4 F90\nG1 Y5\nG1 X0.5\nG1 Y-5\nM30",
            true,
            0.25,
            &[(vec3(0., 0., -4.), Vec3::Z, height)],
        );
    }
    #[test]
    fn shaped_tools_resolve_oblique_normals_and_blind_hole_walls() {
        use crate::program::Profile;
        for profile in [Profile::V, Profile::Drill, Profile::Bull] {
            let mut setup = Setup::default();
            let t = &mut setup.tools[0];
            t.diameter = 4.;
            t.profile = profile;
            t.ball = false;
            let (x, h) = if profile == Profile::Bull {
                t.corner = 1.;
                (1. + 0.5_f32.sqrt(), 1. - 0.5_f32.sqrt())
            } else {
                t.angle = 90.;
                t.tip = if profile == Profile::V { 0.2 } else { 0. };
                (1. + t.tip / 2., 1.)
            };
            let stroke = if profile == Profile::Drill {
                ""
            } else {
                "G1 Y8 F180"
            };
            let mut sim = Simulation::new(
                setup,
                &format!("M3 S5000\nG1 Z-5 F100\n{stroke}\nG0 Z25\nM30"),
            )
            .unwrap();
            assert!(sim.seek(f64::MAX).alarm.is_none());
            let replay = Replay::new(&sim, None);
            let y = if stroke.is_empty() { 0. } else { 3.1 };
            let n = vec3(-1., 0., 1.).normalize();
            for (p, dir) in [(vec3(x, y, h - 5.), n), (vec3(2., y, -1.5), Vec3::NEG_X)] {
                for delta in [-0.018, 0.024] {
                    let d = replay
                        .offset(p - dir * delta, dir)
                        .expect("missing nose intersection");
                    assert!((d - delta).abs() < 0.00002, "{profile:?} {p:?} {d}");
                }
            }
        }
    }
    #[test]
    fn plate_blank_convex_planes_recover_unmachined_corners() {
        let part = crate::workpieces::PARTS
            .iter()
            .find(|p| p.key == "plate")
            .unwrap();
        let (setup, _, blank) = crate::workpieces::prepare(part).unwrap();
        let sim = Simulation::with_stock(setup, "G0 Z5\nM30", blank).unwrap();
        let verified = Replay::new(&sim, Some(part.surface));
        assert!(!verified.preform.is_empty());
        let pts = Target::read(
            include_bytes!("../../cad/advanced/models/plate/preform.stl"),
            &sim.setup,
            sim.blank(),
        )
        .unwrap();
        for &(n, d) in &verified.preform {
            assert!(pts
                .facets
                .iter()
                .all(|f| n.dot(f[0].as_dvec3()) <= d + 1e-6));
        }
        let n = vec3(1., 1., 0.).normalize();
        let p = vec3(72., 47., -9.) + n * 8.;
        assert!(verified.offset(p, n).unwrap().abs() < 0.001);
        assert!(Replay::new(&sim, None).offset(p, n).is_none());
    }
    #[test]
    fn reject_missing_or_invalid_external_normals() {
        let mut sim = Simulation::new(Setup::default(), "G0 Z10\nM30").unwrap();
        sim.seek(f64::MAX);
        assert!(super::probes(&sim, &serde_json::json!([]), None).is_err());
        assert!(super::probes(&sim, &serde_json::json!([[1, 2, 3, 0, 0, 0]]), None).is_err());
        let q = super::probes(&sim, &serde_json::json!([[1, 2, -0.01, 0, 0, 1]]), None).unwrap();
        assert!((q[0].as_f64().unwrap() - 0.01).abs() < 1e-6);
    }
}
