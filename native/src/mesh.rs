use crate::{cam::Target, program::*, stock::*, sweep::Span};
pub(crate) mod contour;
mod finish;
fn polar(r: f32, a: f32, z: f32) -> Vec3 {
    vec3(r * a.cos(), r * a.sin(), z)
}
use glam::{vec3, Mat4, Quat, Vec3};
use std::f32::consts::{FRAC_PI_2, TAU};

pub const AL: f32 = 1.;
pub const STEEL: f32 = 2.;
pub const SLATE: f32 = 3.;
pub const BLACK: f32 = 4.;
pub const PAINT: f32 = 5.;
pub const BLUE: f32 = 6.;
pub const GOLD: f32 = 7.;
pub const LABEL: f32 = 8.;
pub const PATH: f32 = 9.;
pub const BED: f32 = 10.;
pub const FLOOR: f32 = 11.;

pub const POLISHED: f32 = 13.;
pub const LIGHT: f32 = 16.;
pub const INOX: f32 = 18.;
pub const GRAPHITE: f32 = 19.;
pub const PLATE: f32 = 20.;
pub const RUBBER: f32 = 21.;
pub const IVORY: f32 = 22.;
pub const CRIMSON: f32 = 23.;
pub const TEAL: f32 = 24.;
pub const HOSE: f32 = 25.;
pub const LCD: f32 = 26.;
pub const RUN: f32 = 27.;
pub const READY: f32 = 28.;
pub const FAULT: f32 = 29.;
pub const WATER: f32 = 30.;
pub const CERAMIC: f32 = 31.;
pub const LACQUER: f32 = 32.;
pub const ALLOY: f32 = 33.;
pub const BASALT: f32 = 34.;
pub const GASKET: f32 = 35.;
pub const STATUS: f32 = 36.;
pub const ANODIZED: f32 = 37.;
pub const MILL_FINISH: f32 = 38.;
pub const SATIN: f32 = 39.;
pub const INK: f32 = 40.;
pub const LETTERS: f32 = 41.;
pub const ETCHED: f32 = 42.;
pub const GLASS: f32 = 43.;
pub const BIN: f32 = 44.;
const ADHESIVE: f32 = 45.;
pub const WORKPIECE_CAD: f32 = 46.;
const CONTACT: f32 = 47.;

/// Preserve all STL faces (including undercuts), smoothing normals only
/// within a 25 degree crease. Do not triangulate the Z projection for display.
pub fn design_mesh(facets: &[[Vec3; 3]], material: f32) -> Mesh {
    use std::collections::HashMap;
    let mut normals: HashMap<[u32; 3], Vec<(Vec3, usize)>> = HashMap::new();
    let mut sums = Vec::<Vec3>::new();
    let mut mesh = Mesh::default();
    for &[a, b, c] in facets {
        let Some(n) = (b - a).cross(c - a).try_normalize() else {
            continue;
        };
        for (v, u, w) in [(a, b, c), (b, c, a), (c, a, b)] {
            let key = v.to_array().map(|f| if f == 0. { 0 } else { f.to_bits() });
            let corners = normals.entry(key).or_default();
            let index = if let Some(&(_, i)) = corners.iter().find(|(dir, _)| dir.dot(n) > 0.9063) {
                i
            } else {
                let i = sums.len();
                corners.push((n, i));
                sums.push(Vec3::ZERO);
                mesh.vertex(v, n, material, 1.);
                i
            };
            let angle = (u - v).cross(w - v).length().atan2((u - v).dot(w - v));
            sums[index] += n * angle;
            mesh.indices.push(index as u32);
        }
    }
    for (v, sum) in mesh.vertices.iter_mut().zip(sums) {
        v.n = sum.normalize_or_zero().to_array();
    }
    mesh
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    p: [f32; 3],
    n: [f32; 3],
    mat: f32,
    ao: f32,
}
impl Vertex {
    #[cfg(test)]
    pub(crate) fn pos(&self) -> Vec3 {
        Vec3::from_array(self.p)
    }
}
#[derive(Default)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub transform: Mat4,
}
impl Mesh {
    fn vertex(&mut self, p: Vec3, n: Vec3, mat: f32, ao: f32) {
        self.vertices.push(Vertex {
            p: self.transform.transform_point3(p).to_array(),
            n: self.transform.transform_vector3(n).to_array(),
            mat,
            ao,
        });
    }
    fn cell(&mut self, i: u32, d: u32) {
        self.indices
            .extend([i, i + 1, i + d, i + 1, i + d + 1, i + d]);
    }
    pub fn ring(&mut self, z: f32, h: f32, inner: f32, outer: f32, mat: f32) {
        self.lathe(z, h, inner, outer, outer, mat, 128)
    }
    #[allow(clippy::too_many_arguments)]
    pub fn lathe(&mut self, z: f32, h: f32, inner: f32, r: f32, top: f32, mat: f32, count: u32) {
        let b = (h * 0.16).min(0.55).min((r.min(top) - inner) * 0.25);
        let profile = [
            (inner, z),
            (r - b, z),
            (r, z + b),
            (top, z + h - b),
            (top - b, z + h),
            (inner, z + h),
            (inner, z),
        ];
        for pair in profile.windows(2) {
            let ((x, y), (u, v)) = (pair[0], pair[1]);
            if x == 0. && u == 0. {
                continue;
            }
            let start = self.vertices.len() as u32;
            for k in 0..=count {
                let a = k as f32 * TAU / count as f32;
                let normal = polar(v - y, a, x - u).normalize_or_zero();
                self.vertex(polar(x, a, y), normal, mat, 1.);
                self.vertex(polar(u, a, v), normal, mat, 1.);
                if k < count {
                    self.cell(start + 2 * k, 2)
                }
            }
        }
    }
    pub fn block(&mut self, p: Vec3, size: Vec3, mat: f32) {
        for (n, u, v) in [
            (Vec3::X, Vec3::Y, Vec3::Z),
            (Vec3::Y, Vec3::Z, Vec3::X),
            (Vec3::Z, Vec3::X, Vec3::Y),
        ] {
            for s in [-1., 1.] {
                let i = self.vertices.len() as u32;
                for a in [-1., 1.] {
                    for b in [-1., 1.] {
                        self.vertex(p + (n * s + u * a + v * b) * size * 0.5, n * s, mat, 1.);
                    }
                }
                self.cell(i, 2);
            }
        }
    }
    /// Solid cast block with bevelled edges. The bevels share the same envelope
    /// as the axis-aligned box used for fixture clearance.
    pub fn casting(&mut self, p: Vec3, size: Vec3, r: f32, mat: f32) {
        let half = size * 0.5;
        let inset = half - r.min(half.min_element() * 0.95);
        let axes = [Vec3::X, Vec3::Y, Vec3::Z];
        let mut face = |v: &[Vec3], normal: Vec3| {
            let i = self.vertices.len() as u32;
            for pt in v {
                self.vertex(p + *pt, normal.normalize(), mat, 1.);
            }
            self.indices.extend([i, i + 1, i + 2]);
            if v.len() == 4 {
                self.indices.extend([i, i + 2, i + 3]);
            }
        };
        for i in 0..3 {
            let a = axes[i];
            let b = axes[(i + 1) % 3];
            let c = axes[(i + 2) % 3];
            for sign in [-1., 1.] {
                let n = a * sign;
                let x = n * half;
                let u = b * inset;
                let v = c * inset;
                face(&[x - u - v, x + u - v, x + u + v, x - u + v], n);
                for side in [-1., 1.] {
                    let q = b * side;
                    let k = x + q * inset;
                    let l = n * inset + q * half;
                    face(&[k - v, l - v, l + v, k + v], n + q);
                    if i == 0 {
                        for z in [-1., 1.] {
                            face(
                                &[k + v * z, l + v * z, (n + q) * inset + c * z * half],
                                n + q + c * z,
                            );
                        }
                    }
                }
            }
        }
    }
    pub fn at(&mut self, m: Mat4, draw: impl FnOnce(&mut Self)) {
        let old = self.transform;
        self.transform *= m;
        draw(self);
        self.transform = old;
    }
    /// Printed face in the local XZ plane. Reuse the two scalar channels on
    /// label vertices alone, so large stock meshes still cost 32 bytes/vertex.
    pub fn print(&mut self, p: Vec3, w: f32, h: f32, bounds: [u32; 4], mat: f32) {
        let [x, y, width, height] = bounds.map(|v| v as f32);
        let start = self.vertices.len() as u32;
        for v in [0., 1.] {
            for u in [0., 1.] {
                self.vertex(
                    p + vec3((u - 0.5) * w, 0., (0.5 - v) * h),
                    Vec3::NEG_Y,
                    mat + (x + width * u) / 4096.,
                    (y + v * height) / 1024.,
                );
            }
        }
        self.cell(start, 2);
    }
    /// A continuously rolled wall, optionally punched through with a second
    /// rounded rectangle. Profiles are joined by actual tangent radii, including
    /// the returns at the back face. Units are mm in the local XZ plane.
    pub fn formed(
        &mut self,
        p: Vec3,
        size: Vec3,
        radius: f32,
        lip: f32,
        opening: Option<(f32, f32, f32, f32)>,
        mat: f32,
    ) {
        let r = radius.min(size.x.min(size.z) * 0.499);
        let lip = lip.min(r * 0.98).min(size.y * 0.49);
        let half = 0.5 * size.y;
        let segments = if r > 16. {
            12
        } else if r > 4. {
            6
        } else {
            3
        };
        let roll = if lip > 4. { 5 } else { 2 };
        let mut last = None;
        // A loop on the rounded rectangle. Cross-section normal is (outward, depth).
        let mut band = |m: &mut Self,
                        shape: (f32, f32, f32, f32),
                        y: f32,
                        inset: f32,
                        out: f32,
                        depth: f32| {
            let (w, h, dz, curve) = shape;
            let start = m.vertices.len() as u32;
            for corner in 0..4 {
                let sx = if corner == 0 || corner == 3 { 1. } else { -1. };
                let sz = if corner < 2 { 1. } else { -1. };
                let c = p + vec3(sx * (w * 0.5 - curve), y, dz + sz * (h * 0.5 - curve));
                for j in 0..=segments {
                    let a = (corner as f32 + j as f32 / segments as f32) * FRAC_PI_2;
                    let n = vec3(a.cos(), 0., a.sin());
                    m.vertex(c + n * (curve - inset), n * out + Vec3::Y * depth, mat, 1.);
                }
            }
            let count = m.vertices.len() as u32 - start;
            if let Some(prev) = last {
                for i in 0..count {
                    let j = (i + 1) % count;
                    m.indices.extend([
                        prev + i,
                        prev + j,
                        start + i,
                        start + i,
                        prev + j,
                        start + j,
                    ]);
                }
            }
            last = Some(start);
            start
        };
        let skin = (size.x, size.z, 0., r);
        let mut ends = [0; 2];
        for face in [1., -1.] {
            for j in 0..=roll {
                let t = if face > 0. { roll - j } else { j };
                let a = t as f32 / roll as f32 * FRAC_PI_2;
                let start = band(
                    self,
                    skin,
                    face * (half - lip + lip * a.sin()),
                    lip * (1. - a.cos()),
                    a.cos(),
                    face * a.sin(),
                );
                if t == roll {
                    ends[usize::from(face < 0.)] = start;
                }
            }
        }
        if let Some(hole) = opening {
            for face in [-1., 1.] {
                for j in 0..=roll {
                    let t = if face < 0. { roll - j } else { j };
                    let a = t as f32 / roll as f32 * FRAC_PI_2;
                    band(
                        self,
                        hole,
                        face * (half - lip + lip * a.sin()),
                        -lip * (1. - a.cos()),
                        -a.cos(),
                        face * a.sin(),
                    );
                }
            }
            band(self, skin, half, lip, 0., 1.);
        } else {
            let count = 4 * (segments + 1);
            for (i, start) in ends.into_iter().enumerate() {
                let k = self.vertices.len() as u32;
                let sign = if i == 0 { 1. } else { -1. };
                self.vertex(p + Vec3::Y * half * sign, Vec3::Y * sign, mat, 1.);
                for j in 0..count {
                    self.indices.extend([k, start + j, start + (j + 1) % count]);
                }
            }
        }
    }
    pub fn panel(&mut self, p: Vec3, size: Vec3, radius: f32, lip: f32, mat: f32) {
        self.formed(p, size, radius, lip, None, mat);
    }
    pub fn upright(&mut self, p: Vec3, size: Vec3, radius: f32, lip: f32, mat: f32) {
        self.front(p, |m| {
            m.panel(Vec3::ZERO, vec3(size.x, size.z, size.y), radius, lip, mat)
        });
    }
    /// Cast housing with a convex X/Z profile, CCW as seen from the front.
    /// Generate real bevel faces instead of painting edge lines.
    pub fn profile(&mut self, outline: &[(f32, f32)], y: f32, depth: f32, bevel: f32, mat: f32) {
        let n = outline.len();
        let point = |i: usize| {
            let (x, z) = outline[i % n];
            vec3(x, 0., z)
        };
        let inward = |i: usize| (point(i + 1) - point(i)).cross(Vec3::Y).normalize();
        let inset = |i: usize| {
            let a = inward(i + n - 1);
            let b = inward(i);
            point(i) + (a + b) * (bevel / (1. + a.dot(b)).max(0.001))
        };
        let face = |m: &mut Mesh, q: [Vec3; 4], normal: Vec3| {
            let k = m.vertices.len() as u32;
            for p in q {
                m.vertex(p, normal, mat, 1.);
            }
            m.indices.extend([k, k + 1, k + 2, k, k + 2, k + 3]);
        };
        let half = depth * 0.5;
        for i in 0..n {
            let (a, b) = (point(i), point(i + 1));
            let back = Vec3::Y * (y + half - bevel);
            let front = Vec3::Y * (y - half + bevel);
            // Blend the tangent on rolled sections, retaining the geometric
            // normals of creases, flats and the end caps.
            let normal = |other| {
                let n = -inward(i);
                let q = -inward(other);
                if n.dot(q) > 0.987 {
                    (n + q).normalize()
                } else {
                    n
                }
            };
            let start = self.vertices.len() as u32;
            for off in [front, back] {
                self.vertex(a + off, normal(i + n - 1), mat, 1.);
                self.vertex(b + off, normal(i + 1), mat, 1.);
            }
            self.cell(start, 2);
        }
        for s in [-1., 1.] {
            let edge = Vec3::Y * (y + s * (half - bevel));
            let outer = Vec3::Y * (y + s * half);
            for i in 0..n {
                face(
                    self,
                    [
                        point(i) + edge,
                        point(i + 1) + edge,
                        inset(i + 1) + outer,
                        inset(i) + outer,
                    ],
                    (Vec3::Y * s - inward(i)).normalize(),
                );
            }
            let start = self.vertices.len() as u32;
            for i in 0..n {
                self.vertex(inset(i) + outer, Vec3::Y * s, mat, 1.);
            }
            for i in 1..n as u32 - 1 {
                self.indices.extend([start, start + i, start + i + 1]);
            }
        }
    }
    pub fn front(&mut self, p: Vec3, draw: impl FnOnce(&mut Self)) {
        self.at(
            Mat4::from_translation(p) * Mat4::from_rotation_x(FRAC_PI_2),
            draw,
        )
    }
    pub fn screw(&mut self, x: f32, y: f32, z: f32, r: f32) {
        self.front(vec3(x, y, z), |m| m.bolt(0., 0., 0., r));
    }
    pub fn stripe(&mut self, a: Vec3, b: Vec3, width: f32, mat: f32) {
        let d = b - a;
        self.at(
            Mat4::from_translation((a + b) * 0.5) * Mat4::from_rotation_y(-d.z.atan2(d.x)),
            |m| {
                m.block(
                    Vec3::ZERO,
                    vec3(d.length() + width * 0.25, 0.55, width),
                    mat,
                )
            },
        );
    }
    pub fn line(&mut self, a: Vec3, b: Vec3, r: f32, mat: f32) {
        if (b - a).length() < 0.001 {
            return;
        }
        let rot = Quat::from_rotation_arc(Vec3::Z, (b - a).normalize());
        self.at(Mat4::from_rotation_translation(rot, a), |m| {
            m.lathe(-0.035, (b - a).length() + 0.07, 0., r, r, mat, 10)
        });
    }
    pub fn bolt(&mut self, x: f32, y: f32, z: f32, r: f32) {
        self.at(Mat4::from_translation(vec3(x, y, z)), |m| {
            m.lathe(0., 0.32, 0., r * 1.35, r * 1.35, BLACK, 20);
            m.lathe(0.3, 0.9, 0., r, r, STEEL, 20);
            m.lathe(1.2, 0.12, 0., r * 0.57, r * 0.57, BLACK, 6);
        })
    }
    // Parametric patch. Adjacent patches can share positions with distinct normals at sharp edges.
    pub(crate) fn patch(
        &mut self,
        w: usize,
        h: usize,
        material: f32,
        point: impl Fn(usize, usize) -> (Vec3, f32),
    ) {
        let stride = w + 1;
        let start = self.vertices.len();
        for j in 0..=h {
            for i in 0..=w {
                let (p, ao) = point(i, j);
                self.vertex(p, Vec3::Z, material, ao);
                if i < w && j < h {
                    self.cell((start + i + j * stride) as u32, stride as u32)
                }
            }
        }
        for j in 0..=h {
            for i in 0..=w {
                let idx = start + j * stride + i;
                let pos = |n: usize| Vec3::from_array(self.vertices[n].p);
                let dx =
                    pos(if i < w { idx + 1 } else { idx }) - pos(if i > 0 { idx - 1 } else { idx });
                let dy = pos(if j < h { idx + stride } else { idx })
                    - pos(if j > 0 { idx - stride } else { idx });
                self.vertices[idx].n = dy.cross(dx).try_normalize().unwrap_or(Vec3::Z).to_array();
            }
        }
    }
}

pub fn table() -> Mesh {
    let mut m = Mesh::default();
    // Ground C face, mounting-hole circle, three turned lands and a single
    // index. The contact plane remains exactly at Z=0.
    m.ring(-19., 3., 0., 143., STEEL);
    m.ring(-16., 10., 0., 145., MILL_FINISH);
    m.ring(-6., 1., 0., 145., BLACK);
    m.lathe(-5., 5., 0., 145., 143., 17., 180);
    m.block(vec3(0., -145., -10.), vec3(2.8, 0.8, 10.), BLACK);
    m.block(vec3(0., -145.5, -9.), vec3(1., 0.25, 9.), LABEL);
    m
}

pub fn tool(t: &Tool) -> Mesh {
    let mut m = Mesh::default();
    let r = t.diameter * 0.5;
    let z = if t.ball && t.taper > 0. {
        r * (1. - t.taper.to_radians().sin())
    } else {
        t.rise(r)
    };
    if t.ball {
        m.patch(40, 15, STEEL, |i, j| {
            let b = FRAC_PI_2 * j as f32 / 15.;
            (
                polar(r * b.sin() * 0.86, TAU * i as f32 / 40., r * (1. - b.cos())),
                1.,
            )
        });
    }
    if !t.ball && t.nose().is_some() {
        m.patch(56, 22, STEEL, |i, j| {
            let h = z * (j as f32 / 22.).powi(2);
            (polar(t.radius_at(h) * 0.86, TAU * i as f32 / 56., h), 1.)
        });
        if t.radius_at(0.) > 0. {
            m.lathe(
                0.,
                0.002,
                0.,
                t.radius_at(0.) * 0.86,
                t.radius_at(0.) * 0.86,
                STEEL,
                56,
            )
        }
    }
    if t.length > z {
        if t.taper > 0. {
            let steps = 24usize;
            for k in 0..steps {
                let z0 = z + (t.length - z) * k as f32 / steps as f32;
                let z1 = z + (t.length - z) * (k + 1) as f32 / steps as f32;
                let r0 = t.radius_at(z0) * if z0 <= t.flute { 0.86 } else { 1.0 };
                let r1 = t.radius_at(z1) * if z1 <= t.flute { 0.86 } else { 1.0 };
                m.lathe(z0, z1 - z0, 0., r0, r1, STEEL, 40);
            }
        } else {
            m.lathe(z, (t.flute - z).max(0.), 0., r * 0.86, r * 0.86, STEEL, 40);
        }
    }
    for tooth in 0..t.teeth {
        let color = match t.profile {
            crate::program::Profile::Drill => BED,
            crate::program::Profile::Bull => STEEL,
            _ if t.ball => SLATE,
            _ => GOLD,
        };
        let helix = if t.profile == crate::program::Profile::V {
            0.10
        } else {
            0.63
        };
        m.patch(7, 52, color, |i, j| {
            let z = if z == 0. {
                j as f32 * t.flute / 52.
            } else if j < 16 {
                z * (j as f32 / 16.).powi(2)
            } else {
                z + (j - 16) as f32 * (t.flute - z) / 36.
            };
            let theta = TAU * (tooth as f32 + i as f32 * 0.076) / t.teeth as f32 + z / r * helix;
            let edge = t.radius_at(z);
            (polar(edge * (1. - 0.023 * i as f32), theta, z), 1.)
        });
    }
    if t.flute < t.length && t.taper == 0. {
        let sr = t.max_shank() * 0.5;
        let tr = ((sr - r).max(0.)).min(t.length - t.flute);
        if tr > 1e-4 {
            m.lathe(t.flute, tr, 0., r, sr, STEEL, 40);
        }
        if t.length > t.flute + tr {
            m.ring(t.flute + tr, t.length - t.flute - tr, 0., sr, STEEL);
        }
    }
    let l = t.length;
    let h = t.holder * 0.5;
    let top_r = t.radius_at(l);
    m.lathe(l, 3., 0., top_r.max(h * 0.65), h, BLACK, 64);
    m.ring(l + 3., 2., 0., h, STEEL);
    m.ring(l + 5., 4.5, 0., h - 2.45, SLATE);
    m.ring(l + 9.5, 2.5, 0., h, INOX);
    m.ring(l + 12., 2., 0., h, STEEL);
    m.lathe(l + 14., 4., 0., 5., 4., STEEL, 48);
    m.lathe(l + 18., 2., 0., 2.6, 2.6, BLACK, 32);
    m.lathe(l + 20., 1.5, 0., 3.5, 3.2, STEEL, 40);
    m
}
/// Batch each continuous row of supported bottom cells into one quad. Draw
/// the diagnostic overlay only in fixture coordinates, never in stock STL.
pub fn seat_map(s: &Setup, grid: &Stock) -> Mesh {
    let mut mesh = Mesh::default();
    for y in 0..grid.rows {
        let mut from = None;
        for x in 0..=grid.cols {
            if grid
                .cell(x, y)
                .first()
                .is_some_and(|v| crate::audit::seated(grid, s, x, y, v.lo))
            {
                from.get_or_insert(x);
            } else if let Some(start) = from.take() {
                let i = mesh.vertices.len() as u32;
                for b in [y, y + 1] {
                    for a in [start, x] {
                        let p = grid.origin + glam::vec2(a as f32, b as f32) * grid.step;
                        mesh.vertex(p.extend(s.lift() + 0.075), Vec3::Z, CONTACT, 1.);
                    }
                }
                mesh.cell(i, 2);
            }
        }
    }
    mesh
}

pub fn fixture(setup: &Setup) -> Mesh {
    let mut m = table();
    let level = setup.height + setup.lift();
    if setup.bonded {
        // Six low heads on the existing Ø212 mounting circle. The shoulder
        // and every screw stay below the protected workpiece contact plane.
        let land = setup.lift() - 0.30;
        m.ring(0., 0.7, 0., 113., GRAPHITE);
        m.ring(0.7, 3.1, 0., 115., SLATE);
        if setup.drive.full_tilt && setup.drive.riser_26 {
            m.ring(3.8, 6.2, 0., 98.4, MILL_FINISH);
            let r = if crate::turnover::enabled(setup) && setup.width <= 136. {
                73.
            } else {
                92.
            };
            m.lathe(10., 2., 0., r + 4., r, STEEL, 128);
            m.ring(12., land - 14., 0., r, SLATE);
            m.lathe(land - 2., 2., 0., r, r - 2., MILL_FINISH, 128);
        } else {
            m.ring(3.8, land - 3.8, 0., 98.4, MILL_FINISH);
        }
        for r in [99.4, 112.8] {
            m.ring(3.8, 0.04, r, r + 0.42, STEEL);
        }
        for k in 0..6 {
            let angle = TAU * (k as f32 / 6. + 1. / 24.);
            let p = polar(106., angle, 3.8);
            m.at(
                Mat4::from_rotation_translation(Quat::from_rotation_z(angle), p),
                |m| {
                    m.ring(0., 0.18, 0., 5.65, BLACK);
                    m.ring(0.18, 0.29, 0., 5.21, STEEL);
                    m.lathe(0.47, 1.06, 0., 4.38, 4.11, GRAPHITE, 40);
                    m.lathe(1.53, 0.05, 0., 2.49, 2.39, STEEL, 6);
                    m.lathe(1.58, 0.02, 0., 2.17, 2.17, BLACK, 6);
                },
            );
        }
        // The film is confined to the stock footprint. Through pockets
        // expose this matte layer, never a gold patch of workpiece metal.
        if setup.round {
            m.ring(land, 0.3, 0., setup.width * 0.5, ADHESIVE);
        } else {
            m.block(
                vec3(0., 0., land + 0.15),
                vec3(setup.width, setup.depth, 0.3),
                ADHESIVE,
            );
        }
    }
    for (center, size) in setup.rails() {
        m.casting(center + Vec3::Z * level, size, 0.18, STEEL);
    }
    for (center, size) in setup.jaws() {
        let (shoe, extent) = Setup::shoe(&(center, size));
        let p = shoe + Vec3::Z * level;
        let cap = (extent.z * 0.08).min(0.036);
        m.casting(
            p - Vec3::Z * (cap * 0.5),
            extent - Vec3::Z * cap,
            0.38_f32.min(extent.z * 0.15),
            MILL_FINISH,
        );
        let r = (extent.x.min(extent.y) * 0.32).min(4.85);
        m.at(
            Mat4::from_translation(p + Vec3::Z * (extent.z * 0.5 - cap)),
            |m| {
                m.ring(0., cap / 3., 0., r, BLACK);
                m.lathe(cap / 3., cap / 3., 0., r * 0.82, r * 0.82, STEEL, 28);
                m.lathe(2. * cap / 3., cap / 3., 0., r * 0.46, r * 0.46, BLACK, 6);
            },
        );
        // Lower the machined top face enough to keep all the socket
        // hardware inside the very same height used for interference checks.
        let inset = 0.05_f32.min(setup.jaw * 0.2);
        let c = center + Vec3::Z * (level - inset * 0.5);
        m.casting(c, size - Vec3::Z * inset, 0.52, SLATE);
        let z = setup.jaw + setup.lift() - inset;
        let along_x = center.x == 0.;
        let tangent = if along_x { Vec3::X } else { Vec3::Y };
        let outward = center.truncate().normalize().extend(0.);
        let top = vec3(c.x, c.y, z);
        if z > 1.2 && size.dot(tangent) > 8. {
            let face_width = size.dot(tangent);
            m.casting(
                c - outward * 5.1,
                tangent * face_width + outward.abs() * 1.8 + Vec3::Z * z,
                0.25,
                BED,
            );
            for offset in [-1., 1.] {
                let q = top + tangent * (face_width * 0.32 * offset);
                m.at(Mat4::from_translation(q), |m| {
                    m.lathe(-0.3, 0.32, 0., 1.3, 1.3, BLACK, 16);
                    m.lathe(0.02, 0.025, 0., 0.78, 0.78, STEEL, 6);
                });
            }
        }
        // Recessed socket, entirely inside the fixture envelope.
        if z > 0.25 {
            let r = (size.dot(tangent) * 0.41).min(3.);
            m.at(Mat4::from_translation(vec3(c.x, c.y, z - 0.24)), |m| {
                m.lathe(0., 0.25, 0., r, r, STEEL, 32);
                m.lathe(0.25, 0.01, 0., r * 0.63, r * 0.63, BLACK, 6);
            })
        }
    }
    m
}
pub fn path(program: &Program, index: usize) -> Mesh {
    let mut m = Mesh::default();
    // Restrict the preview to the local neighbourhood. Long programs can have 750k segments.
    for (j, v) in program
        .moves
        .iter()
        .enumerate()
        .skip(index.saturating_sub(40))
        .take(125)
    {
        if program.flip.is_some_and(|f| (index <= f) != (j <= f)) {
            continue;
        }
        let a = v.from.pos;
        let b = v.to.pos;
        let d = b - a;
        if d.length_squared() < 1e-8 {
            continue;
        }
        let color = if v.kind == 0 {
            14.
        } else if j < index {
            PATH
        } else {
            15.
        };
        let left = d.cross(Vec3::Z).try_normalize().unwrap_or(Vec3::Y) * 0.18;
        let up = d.cross(left).normalize() * 0.18;
        for side in [left, up] {
            let id = m.vertices.len() as u32;
            for p in [a + side, a - side, b + side, b - side] {
                m.vertex(p, Vec3::Z, color, 1.);
            }
            m.cell(id, 2)
        }
    }
    m
}
pub fn chips() -> Mesh {
    let mut m = Mesh::default();
    for i in 0..64 {
        let a = i as f32 * 2.39996;
        m.at(
            Mat4::from_translation(polar(1., a, 0.))
                * Mat4::from_rotation_x(a * 3.)
                * Mat4::from_rotation_z(a),
            |m| m.block(Vec3::ZERO, vec3(0.19, 0.14, 0.87), POLISHED),
        );
    }
    m
}
impl Mesh {
    fn face(&mut self, p: Vec3, u: Vec3, v: Vec3, n: Vec3, dev: f32) {
        let i = self.vertices.len() as u32;
        for q in [p, p + u, p + v, p + u + v] {
            self.vertex(q, n, AL, dev)
        }
        self.cell(i, 2);
    }
}
fn top_normal(s: &Stock, x: usize, y: usize, z: f32) -> Vec3 {
    let mut v = Vec3::new(0., 0., 1.);
    // Smooth only shading across shallow terraces. Reject the opposite wall at a step.
    for d in 0..2 {
        let mut sum = 0.;
        let mut weight = 0.;
        let mut prev = [z; 2];
        for k in 1isize..=6 {
            let mut h = [z; 2];
            for (idx, side) in [-k, k].into_iter().enumerate() {
                let p = if d == 0 {
                    s.top(x.wrapping_add_signed(side), y)
                } else {
                    s.top(x, y.wrapping_add_signed(side))
                };
                h[idx] = p
                    .filter(|q| (q - z).abs() < s.step.x * (k as f32 + 1.) * 1.35)
                    .unwrap_or(prev[idx]);
            }
            prev = h;
            sum += (h[0] - h[1]) * k as f32;
            weight += 2. * (k * k) as f32;
        }
        v[d] = sum / (s.step[d] * weight)
    }
    v.normalize()
}
fn wall_normal(stock: &Stock, x: usize, y: usize, outside: bool, mut normal: Vec3, z: f32) -> Vec3 {
    // Estimate the wall tangent from a wider occupancy stencil.

    let mut grad = Vec3::ZERO;
    for j in -6isize..=6 {
        for k in -6isize..=6 {
            if stock
                .cell(x.wrapping_add_signed(j), y.wrapping_add_signed(k))
                .iter()
                .any(|s| z > s.lo && z < s.hi)
            {
                let weight = (42. - (j * j + k * k) as f32).max(0.);
                grad -= vec3(j as f32, k as f32, 0.) * weight;
            }
        }
    }
    if grad.dot(normal) > 0. {
        normal = grad.normalize()
    }
    if outside
        && (stock.center(x, y).length() + stock.step.x - stock.origin.x.abs()).abs()
            < stock.step.x * 1.8
        && (stock.origin.x - stock.origin.y).abs() < 0.001
    {
        normal = stock.center(x, y).extend(0.).normalize_or_zero();
    }
    normal
}

#[derive(Clone, Copy)]
pub enum StockView<'a> {
    Surface,
    Columns(Option<&'a Target>),
    Export,
}

// A contour is opt-in for export. Measurements and signed deviation
// always read the original columns, never the presentation surface.
pub fn stock_mesh(
    stock: &Stock,
    block: usize,
    mode: StockView<'_>,
    contour: Option<&contour::Frame<'_>>,
) -> Mesh {
    let mut m = Mesh::default();
    let x0 = block % stock.nx * TILE;
    let y0 = block / stock.nx * TILE;
    let x1 = (x0 + TILE).min(stock.cols);
    let exact = matches!(mode, StockView::Export);
    let target = match mode {
        StockView::Columns(t) => t,
        _ => None,
    };
    let mut surface = if matches!(mode, StockView::Surface) {
        finish::Patch::build(stock, x0, y0)
    } else {
        None
    };
    let grid = contour
        .filter(|_| exact || surface.is_some())
        .map(|f| contour::Grid::build(f, x0, y0, !exact));
    if let (Some(patch), Some(grid)) = (&mut surface, &grid) {
        patch.contact_edges(stock, grid);
    }

    for y in y0..(y0 + TILE).min(stock.rows) {
        let mut merged_to = x0;
        for x in x0..x1 {
            let c = stock.cell(x, y);
            if c.is_empty() {
                continue;
            }
            let p = (stock.origin + glam::vec2(x as f32, y as f32) * stock.step).extend(0.);
            let dx = Vec3::X * (stock.origin.x + (x + 1) as f32 * stock.step.x - p.x);
            let dy = Vec3::Y * (stock.origin.y + (y + 1) as f32 * stock.step.y - p.y);
            let neighbors = [
                stock.cell(x.wrapping_sub(1), y),
                stock.cell(x + 1, y),
                stock.cell(x, y.wrapping_sub(1)),
                stock.cell(x, y + 1),
            ];
            let offset = grid
                .as_ref()
                .map_or([contour::Offset::default(); 4], |g| g.cell(x, y));
            let displaced = offset.iter().any(|q| q.xy != glam::Vec2::ZERO);
            let points = || {
                let base = [p, p + dx, p + dx + dy, p + dy];
                std::array::from_fn(|i| base[i] + offset[i].xy.extend(0.))
            };
            for (layer, &span) in c.iter().enumerate() {
                let corners = surface.as_ref().map(|s| s.corners(x, y, layer, c.len()));
                let diff = target.map_or(0., |tar| span.hi - tar.heights[y * stock.cols + x]);
                if let (Some(patch), Some(ids)) = (&mut surface, corners) {
                    let points = points();
                    let mid = stock.center(x, y);
                    let side = |z| finish::groove_normal(stock, x, y, z);
                    let hi = if layer + 1 < c.len() {
                        side(span.hi).filter(|n| n.z >= 0.)
                    } else {
                        None
                    };
                    let lo = if layer > 0 {
                        side(span.lo).filter(|n| n.z <= 0.)
                    } else {
                        None
                    };
                    patch.cap(&mut m, ids, points, mid.extend(span.hi), 1, hi);
                    patch.cap(&mut m, ids, points, mid.extend(span.lo), 0, lo);
                } else if displaced {
                    // A fan preserves the measured centre even for an
                    // asymmetric corner cut very close to a sample.
                    for (height, n) in [(span.hi, Vec3::Z), (span.lo, -Vec3::Z)] {
                        let start = m.vertices.len() as u32;
                        m.vertex(stock.center(x, y).extend(height), n, AL, diff);
                        for q in points() {
                            m.vertex(q.with_z(height), n, AL, diff)
                        }
                        for i in 0..4 {
                            let (a, b) = (start + 1 + i, start + 1 + (i + 1) % 4);
                            m.indices.extend(if n.z > 0. {
                                [start, a, b]
                            } else {
                                [start, b, a]
                            });
                        }
                    }
                } else if x >= merged_to || c.len() > 1 {
                    let mut end = x + 1;
                    if !exact && c.len() == 1 {
                        while end < x1
                            && (span.hi == 0. || end < x + 4)
                            && stock.cell(end, y) == c
                            && target.is_none_or(|tar| {
                                tar.heights[y * stock.cols + x] == tar.heights[y * stock.cols + end]
                            })
                        {
                            end += 1;
                        }
                    }
                    merged_to = end;
                    let mut normal = Vec3::Z;
                    if matches!(mode, StockView::Columns(_)) && c.len() == 1 && span.hi < 0. {
                        normal = top_normal(stock, x, y, span.hi);
                    }
                    let run = Vec3::X * (stock.origin.x + end as f32 * stock.step.x - p.x);
                    m.face(p + Vec3::Z * span.hi, run, dy, normal, diff);
                    m.face(p + Vec3::Z * span.lo, dy, run, -Vec3::Z, diff);
                }
                let sides = [
                    (p, dy, -Vec3::X),
                    (p + dx + dy, -dy, Vec3::X),
                    (p + dx, -dx, -Vec3::Y),
                    (p + dy, dx, Vec3::Y),
                ];
                for (i, &other) in neighbors.iter().enumerate() {
                    if other == c {
                        continue;
                    }
                    let (start, dir, mut normal) = sides[i];
                    let [left_id, right_id] = [[0, 3], [2, 1], [1, 0], [3, 2]][i];
                    let (u, v) = (offset[left_id], offset[right_id]);
                    let a = start + u.xy.extend(0.);
                    let b = start + dir + v.xy.extend(0.);
                    let tangent = (b - a).truncate().perp().normalize_or_zero().extend(0.);
                    let edge_normal = |o: contour::Offset, fallback: Vec3| {
                        let n = o.normal.extend(0.);
                        if n.dot(tangent) > 0.5 {
                            n
                        } else if displaced {
                            tangent
                        } else {
                            fallback
                        }
                    };
                    let mut prev = span.lo;
                    for adjacent in other
                        .iter()
                        .copied()
                        .chain(std::iter::once(Span::new(span.hi, span.hi)))
                    {
                        let upper = span.hi.min(adjacent.lo);
                        if upper > prev {
                            if let (Some(patch), Some(ids)) = (&surface, corners) {
                                let [[la, ha], [lb, hb]] = patch.wall(
                                    ids,
                                    i,
                                    prev,
                                    upper,
                                    usize::from(prev != span.lo),
                                    usize::from(upper == span.hi),
                                );
                                if ha > la || hb > lb {
                                    let normal = if displaced
                                        || !other.is_empty() && upper - prev < stock.step.x * 2.5
                                    {
                                        normal
                                    } else {
                                        wall_normal(
                                            stock,
                                            x,
                                            y,
                                            other.is_empty(),
                                            normal,
                                            (upper + prev) * 0.5,
                                        )
                                    };
                                    let j = m.vertices.len() as u32;
                                    // At a split knot on a shallow chamfer the
                                    // small riser inherits the measured slope.
                                    // Flat shoulders and tall walls stay sharp.
                                    let slope = (other.len() == 1
                                        && upper - prev <= stock.step.max_element() * 1.35)
                                        .then(|| patch.normal(ids, usize::from(upper == span.hi)))
                                        .filter(|n| n.z.abs() > 0.35 && n.z.abs() < 0.9999);
                                    let at_height = |z| {
                                        if other.len() > 1
                                            && upper - prev < stock.step.max_element() * 20.
                                        {
                                            finish::groove_normal(stock, x, y, z)
                                                .filter(|n| n.dot(tangent) > 0.)
                                                .or(slope)
                                        } else {
                                            slope
                                        }
                                    };
                                    let n0 = at_height(prev);
                                    let n1 = at_height(upper);
                                    for (q, off, n) in [
                                        (a.with_z(la), u, n0),
                                        (a.with_z(ha), u, n1),
                                        (b.with_z(lb), v, n0),
                                        (b.with_z(hb), v, n1),
                                    ] {
                                        m.vertex(
                                            q,
                                            n.unwrap_or_else(|| edge_normal(off, normal)),
                                            AL,
                                            0.,
                                        );
                                    }
                                    if ha > la {
                                        m.indices.extend([j, j + 1, j + 2]);
                                    }
                                    if hb > lb {
                                        m.indices.extend([j + 1, j + 3, j + 2]);
                                    }
                                }
                                prev = prev.max(adjacent.hi);
                                if prev >= span.hi {
                                    break;
                                }
                                continue;
                            }
                            if !exact && !displaced {
                                if upper - prev < stock.step.x * 2.5 && !other.is_empty() {
                                    normal = top_normal(stock, x, y, span.hi);
                                } else {
                                    normal = wall_normal(
                                        stock,
                                        x,
                                        y,
                                        other.is_empty(),
                                        normal,
                                        (upper + prev) * 0.5,
                                    );
                                }
                            }
                            if exact {
                                // Split vertical edges at all four incident cells' heights.
                                // The two monotone edge lists remove T-junctions in STL output.
                                let edge = |q: Vec3| {
                                    let ij = ((q.truncate() - stock.origin) / stock.step)
                                        .round()
                                        .as_uvec2();
                                    let mut z: smallvec::SmallVec<[f32; 8]> =
                                        smallvec::smallvec![prev, upper];
                                    for a in 0..2 {
                                        for b in 0..2 {
                                            for n in stock.cell(
                                                (ij.x as usize).wrapping_sub(a),
                                                (ij.y as usize).wrapping_sub(b),
                                            ) {
                                                for h in [n.lo, n.hi] {
                                                    if h > prev && h < upper {
                                                        z.push(h)
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    z.sort_by(f32::total_cmp);
                                    z.dedup();
                                    z
                                };
                                let left = edge(start);
                                let right = edge(start + dir);
                                let (mut l, mut r) = (0, 0);
                                while l + 1 < left.len() || r + 1 < right.len() {
                                    let i = m.vertices.len() as u32;
                                    let x = a.with_z(left[l]);
                                    let y = b.with_z(right[r]);
                                    let z = if r + 1 == right.len()
                                        || l + 1 < left.len() && left[l + 1] <= right[r + 1]
                                    {
                                        l += 1;
                                        a.with_z(left[l])
                                    } else {
                                        r += 1;
                                        b.with_z(right[r])
                                    };
                                    for pt in [x, z, y] {
                                        m.vertex(
                                            pt,
                                            if displaced { tangent } else { normal },
                                            AL,
                                            diff,
                                        );
                                    }
                                    m.indices.extend([i, i + 1, i + 2]);
                                }
                            } else if displaced {
                                let j = m.vertices.len() as u32;
                                for (p, off) in [(a, u), (b, v)] {
                                    let n = edge_normal(off, normal);
                                    m.vertex(p.with_z(prev), n, AL, diff);
                                    m.vertex(p.with_z(upper), n, AL, diff);
                                }
                                m.indices.extend([j, j + 1, j + 2, j + 1, j + 3, j + 2]);
                            } else {
                                m.face(a.with_z(prev), Vec3::Z * (upper - prev), dir, normal, diff);
                            }
                        }
                        prev = prev.max(adjacent.hi);
                        if prev >= span.hi {
                            break;
                        }
                    }
                }
            }
        }
    }
    m
}

pub fn export_stl(stock: &Stock, path: &std::path::Path) -> Result<usize, String> {
    export_with_contour(stock, path, None)
}
pub(crate) fn export_with_contour(
    stock: &Stock,
    path: &std::path::Path,
    frame: Option<&contour::Frame<'_>>,
) -> Result<usize, String> {
    use std::io::{BufWriter, Seek, SeekFrom, Write};
    let write = || -> std::io::Result<usize> {
        let mut out = BufWriter::new(std::fs::File::create(path)?);
        out.write_all(&[0u8; 84])?;
        let mut count = 0u32;
        for i in 0..stock.nx * stock.ny {
            let mesh = stock_mesh(stock, i, StockView::Export, frame);
            for tri in mesh.indices.chunks_exact(3) {
                let points = [tri[0], tri[1], tri[2]].map(|k| mesh.vertices[k as usize].p);
                let n = mesh.vertices[tri[0] as usize].n;
                out.write_all(bytemuck::bytes_of(&n))?;
                out.write_all(bytemuck::bytes_of(&points))?;
                out.write_all(&[0, 0])?;
                count += 1;
            }
        }
        out.seek(SeekFrom::Start(80))?;
        out.write_all(&count.to_le_bytes())?;
        out.flush()?;
        Ok(count as usize)
    };
    write().map_err(|e| e.to_string())
}

#[cfg(test)]
mod finish_tests {
    use super::*;
    fn sample() -> Stock {
        Stock::new(&Setup {
            width: 8.,
            depth: 4.,
            height: 48.,
            pitch: 0.125,
            round: false,
            ..Setup::default()
        })
    }

    #[test]
    fn real_slopes_meet_across_tiles_on_both_faces() {
        let mut s = sample();
        s.fill(|x, y, c| {
            c.push(Span::new(-48. + 0.125 * y as f32, -3. - 0.5 * x as f32));
            Ok(())
        })
        .unwrap();
        // Both surfaces are exact planes. A per-column staircase cannot pass,
        // even if it has cosmetically smooth face normals.
        let mut seam = [0; 2];
        for (block, count) in seam.iter_mut().enumerate() {
            let m = stock_mesh(&s, block, StockView::Surface, None);
            for v in &m.vertices {
                let [x, y, z] = v.p;
                if x.abs() >= 3. || y.abs() >= 1. {
                    continue;
                }
                let n = Vec3::from_array(v.n);
                let (height, normal) = if z > -38. {
                    (-3. - 4. * (x + 4. - 0.0625), vec3(4., 0., 1.))
                } else {
                    (-48. + y + 2. - 0.0625, vec3(0., 1., -1.))
                };
                assert!(
                    (height - z).abs() < 1e-5,
                    "stair step at {:?} instead of {height}",
                    v.p
                );
                assert!(
                    n.dot(normal.normalize()) > 0.9999,
                    "wrong face normal {n:?}"
                );
                if x.abs() < 0.126 {
                    *count += 1;
                }
            }
        }
        assert!(seam.iter().all(|&n| n > 0));
    }

    #[test]
    fn tilted_side_slot_has_two_continuous_faces_and_raw_samples_across_tiles() {
        let mut s = sample();
        s.fill(|x, y, c| {
            if x < 4 {
                c.push(Span::new(-48., 0.));
                return Ok(());
            }
            let dh = 0.125 * (x as f32 * 0.5 + y as f32 * 0.25);
            c.push(Span::new(-48., -30. + dh));
            c.push(Span::new(-16. + dh, 0.));
            Ok(())
        })
        .unwrap();
        for tile in 0..2 {
            let m = stock_mesh(&s, tile, StockView::Surface, None);
            let mut counts = [0; 2];
            for v in &m.vertices {
                let [x, y, z] = v.p;
                if x.abs() > 1. || y.abs() > 1. || z == 0. || z == -48. {
                    continue;
                }
                let face = usize::from(z > -20.);
                let dh = 0.5 * (x + 4. - 0.0625) + 0.25 * (y + 2. - 0.0625);
                assert!(
                    (z - ([-30., -16.][face] + dh)).abs() < 1e-5,
                    "step at {:?}",
                    v.p
                );
                let n = vec3(-0.5, -0.25, 1.).normalize() * [1., -1.][face];
                assert!(n.dot(Vec3::from(v.n)) > 0.999);
                counts[face] += 1;
            }
            assert!(counts.iter().all(|&n| n > 0));
            let raw = stock_mesh(&s, tile, StockView::Columns(None), None);
            assert!(raw.vertices.iter().any(|v| v.p[0] == 0.
                && v.p[1] == 0.
                && v.p[2] < -20.
                && v.p[2] > -35.
                && (v.p[2] - (-30. + 0.5 * 3.9375 + 0.25 * 1.9375)).abs() > 0.001));
        }
    }

    #[test]
    fn keeps_pocket_shoulder_slot_and_undercut() {
        let mut s = sample();
        s.fill(|x, y, c| {
            if x == 10 && y > 3 {
                return Ok(());
            }
            if x > 46 && y > 4 {
                c.push(Span::new(-48., -12.));
                c.push(Span::new(-8., -3.));
            } else {
                c.push(Span::new(-48., if x < 32 { -2. } else { -3. }));
            }
            Ok(())
        })
        .unwrap();
        let mut shoulder = false;
        let mut gap = [false; 2];
        for block in 0..2 {
            let m = stock_mesh(&s, block, StockView::Surface, None);
            for tri in m.indices.chunks_exact(3) {
                let p: Vec<_> = tri
                    .iter()
                    .map(|i| Vec3::from(m.vertices[*i as usize].p))
                    .collect();
                let q = (p[0] + p[1] + p[2]) / 3.;
                if q.y <= -1. {
                    continue;
                }
                assert!(
                    !(-2.75..-2.625).contains(&q.x) || q.x == -2.75,
                    "slot bridged {q:?}"
                );
                if q.x.abs() < 1. && q.z > -3. && q.z < -2. {
                    assert!(q.x.abs() < 1e-6, "rounded shoulder {q:?}");
                    shoulder = true;
                }
                if q.x > 2.3 {
                    if q.z == -8. {
                        gap[0] = true
                    }
                    if q.z == -12. {
                        gap[1] = true
                    }
                }
            }
        }
        assert!(shoulder && gap == [true, true]);
    }
}
