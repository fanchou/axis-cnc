//! Ball-end contact with the design at arbitrary tool angles. All input and
//! output positions use the final workpiece datum (mm). This reads geometry,
//! never modifies stock. A direction points from the ball towards the holder.
mod band;
pub(crate) mod guard;
mod polish;
pub(crate) mod solver;
use glam::{DVec3, Vec3};
use rayon::prelude::*;
use serde_json::{json, Value};

struct Node {
    lo: DVec3,
    hi: DVec3,
    range: std::ops::Range<usize>,
    children: Option<[Box<Node>; 2]>,
}

impl Node {
    fn build(faces: &mut [[Vec3; 3]], start: usize) -> Self {
        let (lo, hi) = faces
            .iter()
            .flatten()
            .fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), &p| {
                (lo.min(p), hi.max(p))
            });
        let range = start..start + faces.len();
        let children = if faces.len() > 10 {
            let k = (hi - lo).max_position();
            let n = faces.len() / 2;
            let key = |f: &[Vec3; 3]| f[0][k] + f[1][k] + f[2][k];
            faces.select_nth_unstable_by(n, |a, b| key(a).total_cmp(&key(b)));
            let (a, b) = faces.split_at_mut(n);
            Some([
                Box::new(Self::build(a, start)),
                Box::new(Self::build(b, start + n)),
            ])
        } else {
            None
        };
        Self {
            lo: lo.as_dvec3(),
            hi: hi.as_dvec3(),
            range,
            children,
        }
    }
    fn upper(&self, ray: &Ray) -> f64 {
        let mut enter = f64::NEG_INFINITY;
        let mut exit = f64::INFINITY;
        for k in 0..3 {
            let lo = self.lo[k] - ray.radius - ray.p[k];
            let hi = self.hi[k] + ray.radius - ray.p[k];
            if ray.axis[k].abs() < 1e-14 {
                if lo > 0. || hi < 0. {
                    return f64::NEG_INFINITY;
                }
            } else {
                let a = lo * ray.inverse[k];
                let b = hi * ray.inverse[k];
                enter = enter.max(a.min(b));
                exit = exit.min(a.max(b));
                if exit < enter {
                    return f64::NEG_INFINITY;
                }
            }
        }
        exit
    }
    fn scan(&self, faces: &[[Vec3; 3]], ray: &Ray, best: &mut f64) {
        if let Some([a, b]) = &self.children {
            let (h, k) = (a.upper(ray), b.upper(ray));
            let order = if h > k {
                [(h, a), (k, b)]
            } else {
                [(k, b), (h, a)]
            };
            for (t, node) in order {
                if t > *best {
                    node.scan(faces, ray, best);
                }
            }
        } else {
            for face in &faces[self.range.clone()] {
                ray.hit(face.map(|q| q.as_dvec3() - ray.p), best);
            }
        }
    }
}

struct Ray {
    p: DVec3,
    axis: DVec3,
    inverse: DVec3,
    radius: f64,
}
impl Ray {
    // The offset of a triangle by a ball has two parallel faces, cylinders
    // around finite edges and spherical vertex caps. Intersect the line with
    // each feature, retaining the first obstruction when approaching from +∞.
    fn hit(&self, [a, b, c]: [DVec3; 3], best: &mut f64) {
        let n = self.axis;
        let r2 = self.radius * self.radius;
        let face = (b - a).cross(c - a);
        let k = n.dot(face);
        if k.abs() > 1e-13 * face.length() {
            let offset = face * (k.signum() * self.radius / face.length());
            let t = (a + offset).dot(face) / k;
            let q = t * n - offset;
            if t > *best
                && [(a, b), (b, c), (c, a)]
                    .iter()
                    .all(|&(u, v)| (v - u).cross(q - u).dot(face) >= 0.)
            {
                *best = t;
                return;
            }
        }
        for (u, v) in [(a, b), (b, c), (c, a)] {
            let t = n.dot(u);
            let dz2 = r2 - (u - n * t).length_squared();
            if dz2 >= -1e-12 {
                *best = best.max(t + dz2.max(0.).sqrt());
            }
            let e = v - u;
            let ee = e.length_squared();
            if ee < 1e-20 {
                continue;
            }
            let w = n - e * (n.dot(e) / ee);
            let ww = w.length_squared();
            if ww < 1e-20 {
                continue;
            }
            let d = u - e * (u.dot(e) / ee);
            let mid = d.dot(w) / ww;
            let h2 = r2 - (d - mid * w).length_squared();
            if h2 < -1e-12 {
                continue;
            }
            let t = mid + (h2.max(0.) / ww).sqrt();
            let f = (t * n - u).dot(e);
            if t > *best && (0.0..=ee).contains(&f) {
                *best = t;
            }
        }
    }
}

pub(crate) struct BallIndex {
    faces: Vec<[Vec3; 3]>,
    root: Node,
}
impl BallIndex {
    pub(crate) fn build(input: &[[Vec3; 3]]) -> Self {
        let mut faces = input.to_vec();
        let root = Node::build(&mut faces, 0);
        Self { faces, root }
    }
    pub(crate) fn contact(&self, p: DVec3, axis: DVec3, radius: f64) -> Option<f64> {
        let ray = Ray {
            p,
            axis,
            inverse: axis.recip(),
            radius,
        };
        let mut best = f64::NEG_INFINITY;
        if self.root.upper(&ray) > best {
            self.root.scan(&self.faces, &ray, &mut best);
        }
        best.is_finite().then_some(best)
    }
}

/// Signed distance to first ball-centre contact along each [x,y,z,i,j,k].
/// A positive value requires withdrawal. Null means the line missed the part.
pub fn contacts(target: &crate::cam::Target, input: &Value) -> Result<Value, String> {
    let radius = input["radius"]
        .as_f64()
        .filter(|r| (0.05..=13.).contains(r))
        .ok_or("无效球刀半径")?;
    let rows = input["rays"]
        .as_array()
        .filter(|r| (1..=100_000).contains(&r.len()))
        .ok_or("球刀查询需要 1–100000 条射线")?;
    if target.facets.is_empty() {
        return Err("请加载三维目标模型".into());
    }
    let rays = rows
        .iter()
        .map(|row| {
            let [x, y, z, i, j, k]: [f64; 6] =
                serde_json::from_value(row.clone()).map_err(|_| "需要刀球中心和刀轴向量")?;
            let p = DVec3::new(x, y, z);
            let axis = DVec3::new(i, j, k).try_normalize().ok_or("无效刀轴")?;
            if !p.is_finite() || p.abs().max_element() > 1000. {
                return Err("球心坐标越界");
            }
            Ok((p, axis))
        })
        .collect::<Result<Vec<_>, &str>>()?;
    let index = BallIndex::build(&target.facets);
    Ok(json!(rays
        .par_iter()
        .map(|&(p, n)| index.contact(p, n, radius))
        .collect::<Vec<_>>()))
}
#[derive(serde::Deserialize)]
struct Finish {
    diameter: f64,
    step: f64,
    tilt: f64,
    #[serde(default)]
    precision: bool,
    #[serde(default)]
    flow: Option<crate::guide::Guide>,
    #[serde(default)]
    polish: bool,
}

#[derive(Clone, Copy)]
struct Pose {
    tip: DVec3,
    a: f64,
    c: f64,
}
impl Pose {
    fn axis(self) -> DVec3 {
        let (s, c) = self.a.to_radians().sin_cos();
        let (sn, cs) = self.c.to_radians().sin_cos();
        DVec3::new(s * sn, s * cs, c)
    }
    fn retract(self) -> Self {
        let n = self.axis();
        Self {
            tip: self.tip + n * ((5. - self.tip.z) / n.z),
            ..self
        }
    }
    fn emit(self, code: &mut String, motion: &str, feed: &str) {
        use std::fmt::Write;
        writeln!(
            code,
            "{motion} X{:.5} Y{:.5} Z{:.5} A{:.4} C{:.4}{feed}",
            self.tip.x, self.tip.y, self.tip.z, self.a, self.c
        )
        .unwrap();
    }
    fn connects(self, next: Self, index: &BallIndex, r: f64, step: f64, guard: f64) -> bool {
        if self.tip.distance(next.tip) > step * 3.0
            || (self.a - next.a).abs() > 3.
            || (self.c - next.c).abs() > 7.
        {
            return false;
        }
        [0.25, 0.5, 0.75].iter().all(|&t| {
            let q = Self {
                tip: self.tip.lerp(next.tip, t),
                a: self.a + (next.a - self.a) * t,
                c: self.c + (next.c - self.c) * t,
            };
            let n = q.axis();
            index
                .contact(q.tip + n * r, n, r + guard)
                .is_none_or(|v| v <= 0.)
        })
    }
}

/// Additional front-side finishing operation for closed solid CAM. The
/// sphere rolls over the vertical envelope. Tilt follows its local slope;
/// the spindle-side clearance is queried separately for each chosen pose.
/// This is a sampling strategy and still needs the normal simulation checks.
pub fn append(
    target: &crate::cam::Target,
    s: &mut crate::program::Setup,
    base: &str,
    options: &Value,
) -> Result<String, String> {
    use crate::program::{Profile, Tool};
    use std::fmt::Write;
    let Finish {
        diameter,
        step,
        tilt,
        precision,
        flow,
        polish,
    } = serde_json::from_value(options.clone()).map_err(|_| "请检查球刀直径、行距和摆角")?;
    if !(1.0..=16.).contains(&diameter)
        || diameter < 4. * s.pitch as f64
        || !(0.05..=diameter * 0.5).contains(&step)
        || !(0.0..=35.).contains(&tilt)
    {
        return Err(
            "球刀直径须为 1–16 mm 且不小于四倍间距，行距为 0.05 mm 至刀具半径，摆角上限为 0–35°"
                .into(),
        );
    }
    let step = if let Some(g) = flow {
        if (g.max_tilt - tilt).abs() > 1e-6 {
            return Err("摆角设置不一致".into());
        }
        let limited = g.step(diameter * 0.5, step)?;
        if limited < 0.05 {
            return Err("目标残高要求的行距低于 0.05 mm".into());
        }
        limited
    } else {
        step
    };
    let mut code = base
        .trim_end()
        .strip_suffix("M30")
        .ok_or("粗加工程序须以 M30 结尾")?
        .to_string();
    let (mut w, mut h) = (target.size.x as f64, target.size.y as f64);
    // Choose the scan axis by projected sloping area. Map both XYZ and
    // signed A/C back to the original datum before testing swept clearance.
    let slope = target
        .facets
        .iter()
        .map(|&[a, b, c]| (b - a).cross(c - a))
        .filter(|n| n.z.abs() > 1e-6 * n.length())
        .map(|n| n.y.abs() as f64 - n.x.abs() as f64)
        .sum::<f64>();
    let along_y = slope > 1e-5 && tilt > 0.;
    if along_y {
        std::mem::swap(&mut w, &mut h);
    }
    let map = |u, v, z| {
        if along_y {
            DVec3::new(v, u, z)
        } else {
            DVec3::new(u, v, z)
        }
    };
    let allowance = if precision { 0.0015 } else { 0.012 };
    let guard = allowance * 0.25;
    let nx = (w / step.min(0.40)).ceil() as usize + 1;
    let ny = (h / step).ceil() as usize + 1;
    if nx * ny > 240_000 {
        return Err("球刀精修超过 24 万个候选点，请增大行距".into());
    }
    let (dx, dy) = (w / (nx - 1) as f64, h / (ny - 1) as f64);
    let index = BallIndex::build(&target.facets);
    let r = diameter * 0.5;
    let id = s.tools.iter().map(|t| t.id).max().unwrap_or(0) + 1;
    let flute = (s.height as f64 / tilt.to_radians().cos() + r + 1.).max(r + 1.);
    s.tools.push(Tool {
        id,
        diameter: diameter as f32,
        flute: flute as f32,
        length: (flute + 9.) as f32,
        holder: 22.,
        ball: true,
        profile: Profile::Standard,
        angle: 0.,
        tip: 0.,
        corner: 0.,
        shank: 0.,
        taper: 0.,
        teeth: 2,
    });
    s.validate()?;
    writeln!(code,"(BALL SURFACE FINISH STEP {step:.4} MAX A {tilt:.2})\nG90 G21 G17 G94\nG0 Z25\nG0 A0 C0\nT{id} M6\nS9000 M3\nM8").unwrap();
    if polish && !precision {
        return Err("精细扫面需启用精密模式".into());
    }
    if let Some(k) = polish::extrusion(target).filter(|_| polish && flow.is_none()) {
        polish::ruled(&mut code, target, &index, k, r, step, tilt)?;
        code.push_str("G0 Z25\nG0 X0 Y0\nG0 A0 C0\nM9\nM5\nM30\n");
        return Ok(code);
    }
    let start = |i: usize| {
        map(
            dx * (i % nx) as f64 - w * 0.5,
            dy * (i / nx) as f64 - h * 0.5,
            0.,
        )
    };
    let levels: Vec<_> = (0..nx * ny)
        .into_par_iter()
        .map(|i| index.contact(start(i), DVec3::Z, r + allowance))
        .collect();
    let mut poses: Vec<Option<Pose>> = (0..nx * ny)
        .into_par_iter()
        .map(|i| {
            let z = levels[i]?;
            if z >= r + allowance - 0.00001 || z - r < -f64::from(s.height) + 0.035 {
                return None;
            }
            let (x, y) = (i % nx, i / nx);
            let at = |x: usize, y: usize| levels[y * nx + x].unwrap_or(z);
            let gx = (at((x + 1).min(nx - 1), y) - at(x.saturating_sub(1), y)) / (2. * dx);
            let gy = (at(x, (y + 1).min(ny - 1)) - at(x, y.saturating_sub(1))) / (2. * dy);
            let normal = DVec3::new(-gx, -gy, 1.).normalize();
            let center = start(i) + DVec3::Z * z;
            if flow.is_some() {
                return Some(Pose {
                    tip: center - DVec3::Z * r,
                    a: 0.,
                    c: 0.,
                });
            }
            // Signed A avoids C-axis reversals at the crown of a dome. Bias
            // towards the surface normal without a rotary singularity at A=0.
            let mut q = Pose {
                tip: center,
                a: tilt * normal.x,
                c: if tilt == 0. {
                    0.
                } else if along_y {
                    80. * normal.x * normal.y
                } else {
                    90. - 80. * normal.x * normal.y
                },
            };
            for _ in 0..4 {
                let n = q.axis();
                if q.a.abs() < 0.001
                    || index
                        .contact(center, n, r + allowance * 7. / 12.)
                        .is_none_or(|t| t <= 0.)
                {
                    q.tip = center - n * r;
                    return Some(q);
                }
                q.a *= 0.5;
            }
            q.a = 0.;
            q.tip = center - DVec3::Z * r;
            Some(q)
        })
        .collect();
    if let Some(g) = flow {
        use crate::guide::Angles;
        // Work in scan order. Signed A and the closest equivalent C avoid
        // unwinding through the surface normal at a change of slope sign.
        poses.par_chunks_mut(nx).enumerate().for_each(|(y, row)| {
            let reverse = y % 2 == 1;
            let mut base = Angles {
                a: 0.,
                c: if along_y || tilt == 0. { 0. } else { 90. },
            };
            let mut i = 0;
            while i < nx {
                if row[i].is_none() {
                    i += 1;
                    continue;
                }
                let first = i;
                while i < nx && row[i].is_some() {
                    i += 1;
                }
                let range = first..i;
                let nth = |k| if reverse { i - k - 1 } else { first + k };
                let path: Vec<_> = (0..range.len())
                    .map(|k| {
                        let x = nth(k);
                        let j = y * nx + x;
                        let z = levels[j].unwrap();
                        let at = |x: usize, y: usize| levels[y * nx + x].unwrap_or(z);
                        let gx =
                            (at((x + 1).min(nx - 1), y) - at(x.saturating_sub(1), y)) / (2. * dx);
                        let gy =
                            (at(x, (y + 1).min(ny - 1)) - at(x, y.saturating_sub(1))) / (2. * dy);
                        let normal = map(-gx, -gy, 1.).normalize();
                        let tangent = map(1., 0., gx) * if reverse { -1. } else { 1. };
                        (start(j) + DVec3::Z * z, g.direction(normal, tangent))
                    })
                    .collect();
                if let Some(solved) = g.follow(&index, &path, base, r, true) {
                    for (k, q) in solved.into_iter().enumerate() {
                        row[nth(k)] = Some(Pose {
                            tip: path[k].0 - q.axis() * r,
                            a: q.a,
                            c: q.c,
                        });
                        base = q;
                    }
                } else {
                    base = Angles { a: 0., c: 0. };
                }
            }
        });
    }
    let links: Vec<bool> = (0..poses.len())
        .into_par_iter()
        .map(|i| {
            if i % nx == 0 {
                return false;
            }
            matches!((poses[i-1],poses[i]),(Some(a),Some(b)) if a.connects(b,&index,r,step,guard))
        })
        .collect();
    let mut count = 0;
    for j in 0..ny {
        let mut previous: Option<Pose> = None;
        for u in 0..nx {
            let i = j * nx + if j % 2 == 0 { u } else { nx - 1 - u };
            let link = u > 0 && links[if j % 2 == 0 { i } else { i + 1 }];
            if !link {
                if let Some(q) = previous.take() {
                    q.retract().emit(&mut code, "G1", " F600");
                }
            }
            if let Some(q) = poses[i] {
                if previous.is_none() {
                    q.retract().emit(&mut code, "G0", "");
                    q.emit(&mut code, "G1", " F120");
                } else {
                    q.emit(&mut code, "G1", " F420");
                }
                count += 1;
                previous = Some(q);
            }
        }
        if let Some(q) = previous {
            q.retract().emit(&mut code, "G1", " F600");
        }
        if code.len() > crate::program::MAX_PROGRAM_BYTES - 100 {
            return Err("精修程序过长，请加大行距".into());
        }
    }
    if count == 0 {
        return Err("没有可精修的正面曲面，请关闭球刀精修或检查零件姿态".into());
    }
    if polish {
        polish::cross(&mut code, target, &index, r)?;
    }
    code.push_str("G0 Z25\nG0 X0 Y0\nG0 A0 C0\nM9\nM5\nM30\n");
    Ok(code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{dvec3, vec3};
    #[test]
    fn signed_tilt_and_lead_drive_a_curved_import_with_limited_step() {
        let mut facets = Vec::new();
        for i in -8..8 {
            let at = |u: i32, y: f32| vec3(u as f32, y, -1. - (u * u) as f32 * 0.055);
            let (a, b, c, d) = (at(i, -6.), at(i + 1, -6.), at(i + 1, 6.), at(i, 6.));
            facets.extend([[a, b, c], [a, c, d]]);
        }
        let model = crate::cam::Target {
            size: vec3(16., 12., 6.),
            heights: vec![],
            facets,
        };
        let mut s = crate::program::Setup::default();
        let nc = append(
            &model,
            &mut s,
            "G0 Z25\nM30",
            &json!({
              "diameter":4.,"step":0.5,"tilt":23.,"precision":true,
              "flow":{"lead":6.0,"lean":4.0,"max_tilt":23.0,"scallop":0.005}
            }),
        )
        .unwrap();
        assert!(nc.contains("STEP 0.2827"));
        let p = crate::program::Program::parse(&nc, &s).unwrap();
        assert!(p.moves.iter().all(|m| m.to.a.abs() <= 23.001));
        assert!(
            p.moves
                .iter()
                .filter(|m| m.kind == 1 && m.to.a != m.from.a && m.to.c != m.from.c)
                .count()
                > 100
        );
    }
    #[test]
    fn slope_in_y_generates_actual_rotary_cutting() {
        let (a, b, c, d) = (
            vec3(-6., -6., -1.),
            vec3(6., -6., -1.),
            vec3(6., 6., -6.),
            vec3(-6., 6., -6.),
        );
        let model = crate::cam::Target {
            size: vec3(12., 12., 8.),
            heights: vec![],
            facets: vec![[a, b, c], [a, c, d]],
        };
        let mut setup = crate::program::Setup::default();
        let nc = append(
            &model,
            &mut setup,
            "G0 Z25\nM30",
            &json!({"diameter":4.,"step":0.3,"tilt":24.,"precision":true}),
        )
        .unwrap();
        let program = crate::program::Program::parse(&nc, &setup).unwrap();
        assert!(program
            .moves
            .iter()
            .any(|m| m.kind == 1 && m.to.a.abs() > 4. && m.to.axis().y > 0.05));
    }
    fn close(t: Option<f64>, expected: f64) {
        let found = t.expect("contact missing");
        assert!((found - expected).abs() < 2e-8, "{found} vs {expected}");
    }
    #[test]
    fn inclined_face_and_reverse_axis_ignore_triangle_winding() {
        let [a, b, c] = [vec3(-8., -8., -6.), vec3(8., -8., 2.), vec3(0., 8., -2.)];
        let normal = dvec3(-0.5, 0., 1.).normalize();
        let start = dvec3(0., 0., -2.);
        for face in [[a, b, c], [b, a, c]] {
            let tree = BallIndex::build(&[face]);
            close(tree.contact(start, DVec3::Z, 2.), 5f64.sqrt());
            close(tree.contact(start, normal, 2.), 2.);
            close(tree.contact(start, -normal, 2.), 2.);
            close(tree.contact(start + normal * 4., normal, 2.), -2.);
        }
    }
    #[test]
    fn open_edge_and_vertex_are_distinct_contacts() {
        let tree = BallIndex::build(&[[Vec3::ZERO, Vec3::X * 5., Vec3::Y * 5.]]);
        close(tree.contact(dvec3(1., -0.6, 0.), DVec3::Z, 1.), 0.8);
        close(
            tree.contact(dvec3(-0.3, -0.4, 0.), DVec3::Z, 1.),
            0.75f64.sqrt(),
        );
        assert!(tree.contact(dvec3(-0.9, -0.9, 0.), DVec3::Z, 1.).is_none());
        close(
            tree.contact(dvec3(-0.6, 1., -2.), DVec3::Y, 2.5),
            1.89f64.sqrt() + 4.,
        );
    }
    #[test]
    fn first_obstruction_seen_from_spindle_wins() {
        let triangles: Vec<_> = (0..24)
            .map(|i| {
                let x = i as f32 - 19.;
                [vec3(x, -4., -4.), vec3(x, 4., -4.), vec3(x, 0., 4.)]
            })
            .collect();
        let tree = BallIndex::build(&triangles);
        close(tree.contact(DVec3::ZERO, DVec3::X, 0.5), 4.5);
        close(tree.contact(DVec3::ZERO, -DVec3::X, 0.5), 19.5);
    }
}

#[cfg(test)]
mod band_tests {
    use super::*;
    use glam::vec3;
    #[test]
    fn normal_band_includes_tangent_but_keeps_air_between_disjoint_surfaces() {
        let sheet = |x: f32| [vec3(x, -1., -2.), vec3(x, 1., -2.), vec3(x, 0., 2.)];
        let idx = BallIndex::build(&[sheet(0.), sheet(4.)]);
        let covered = idx.band(0.03, 0., 0.05);
        assert!(covered.iter().any(|&(a, b)| a <= -1.5 && b >= 1.5));
        assert!(idx.band(0.055, 0., 0.05).is_empty());
        let cap = |z: f32| [vec3(-1., -1., z), vec3(1., -1., z), vec3(0., 1., z)];
        let idx = BallIndex::build(&[cap(-1.), cap(-1.04), cap(-2.)]);
        let ranges = idx.band(0., 0., 0.05);
        assert_eq!(ranges.len(), 2);
        assert!(ranges[0].1 < -1.8 && ranges[1].0 > -1.2);
        assert!((ranges[1].1 + 0.95).abs() < 1e-6);
    }
}
