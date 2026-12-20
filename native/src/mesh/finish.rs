//! Display surface for a dexel tile. Only measured heights participate.
//! A shared corner joins the four incident columns on a continuous sheet.
//! The fan's centre remains at the actual cutter sample. A crease, void or
//! change in the number of intervals keeps the measured edge. A side
//! groove may have several distinct sheets at the same XY coordinate.
use super::{Mesh, Span, Stock, AL, TILE};
use glam::{vec3, Vec3};

const STRIDE: usize = TILE + 1;
const NONE: u32 = u32::MAX;

#[derive(Clone, Copy)]
struct Knot {
    z: f32,
    normal: Vec3,
    index: u32,
}
impl Knot {
    const SPLIT: Self = Knot {
        z: f32::NAN,
        normal: Vec3::ZERO,
        index: NONE,
    };
    fn shared(self) -> bool {
        self.z.is_finite()
    }
}

#[derive(Clone, Copy)]
pub(super) struct Corners([usize; 4]);

pub(super) struct Patch {
    x0: usize,
    y0: usize,
    knots: Vec<[Knot; 2]>,
    // Indexed only for tiles containing undercuts. Each stack is appended
    // after the regular grid so single-layer stock retains the fast path.
    stacks: Vec<usize>,
    lips: Vec<[Option<Lip>; 2]>,
}

#[derive(Clone, Copy)]
struct Lip {
    lo: f32,
    hi: f32,
    z: f32,
    normal: Vec3,
}
impl Lip {
    fn applies(self, z: f32) -> bool {
        (self.lo..=self.hi).contains(&z)
    }
}

// A shared height across a tall wall would bridge the two faces. Fit
// one local plane on just one side and evaluate it at the cutter edge.
// This affects the display cap and its matching wall only, never a dexel.
fn fit_lip(
    s: &Stock,
    x: usize,
    y: usize,
    offset: glam::Vec2,
    anchor: f32,
    split: f32,
) -> Option<Lip> {
    let pitch = s.step.max_element();
    let mut gram = glam::Mat3::ZERO;
    let mut rhs = Vec3::ZERO;
    let mut norm = 0.;
    let (mut lo, mut hi) = (anchor, anchor);
    for j in -2isize..2 {
        for i in -2isize..2 {
            let cell = s.cell(x.wrapping_add_signed(i), y.wrapping_add_signed(j));
            let [p] = cell else {
                if (-1..=0).contains(&i) && (-1..=0).contains(&j) {
                    return None;
                }
                continue;
            };
            if p.hi - p.lo < 2. * pitch {
                return None;
            }
            let z = p.hi - anchor;
            if (p.hi > split) != (anchor > split) || z.abs() > 2.25 * pitch {
                continue;
            }
            lo = lo.min(p.hi);
            hi = hi.max(p.hi);
            let v = vec3(i as f32 + 0.5, j as f32 + 0.5, 1.);
            gram += glam::Mat3::from_cols(v * v.x, v * v.y, v);
            rhs += v * z;
            norm += z * z;
        }
    }
    if hi - lo < 0.15 * pitch || gram.z_axis.z < 4. || gram.determinant() < 0.5 {
        return None;
    }
    let fit = gram.inverse() * rhs;
    let grad = fit.truncate() / s.step;
    let z = anchor + fit.z + grad.dot(offset);
    if norm - fit.dot(rhs) > gram.z_axis.z * (0.12 * pitch).powi(2)
        || grad.length_squared() > 3.5
        || (z - anchor).abs() > pitch
        || (z - split) * (anchor - split) <= 0.
        || z > 0.
        || z < s.floor
    {
        return None;
    }
    Some(Lip {
        lo,
        hi,
        z,
        normal: (-grad).extend(1.).normalize(),
    })
}

// A vertical tangent to an undercut cannot be estimated from a single
// height field. Integrate the first moment of occupied intervals in a
// ball around the sample. Never connect sheets or move a vertex. Require
// distinct nearby endpoints so a square slot keeps its sharp corners.
pub(super) fn groove_normal(stock: &Stock, x: usize, y: usize, z: f32) -> Option<Vec3> {
    let step = stock.step;
    let unit = step.min_element();
    let radius2 = (3.5 * unit).powi(2);
    let mut moment = Vec3::ZERO;
    let mut first = None;
    let mut varying = false;
    for j in -3isize..=3 {
        for i in -3isize..=3 {
            let dx = i as f32 * step.x;
            let dy = j as f32 * step.y;
            let square = radius2 - dx * dx - dy * dy;
            if square <= 0. {
                continue;
            }
            let h = square.sqrt();
            for s in stock.cell(x.wrapping_add_signed(i), y.wrapping_add_signed(j)) {
                let lo = (s.lo - z).max(-h);
                let hi = (s.hi - z).min(h);
                if hi > lo {
                    moment -= vec3(dx, dy, 0.5 * (lo + hi)) * (hi - lo);
                }
                // At the tangent itself the next column can miss the
                // integration ball entirely. Its cut endpoints still tell
                // us whether this is a curve or a plane.
                if !varying {
                    for dz in [s.lo - z, s.hi - z] {
                        if dz.abs() < 12. * unit && dz.abs() > 0.025 * unit {
                            let a = first.get_or_insert(dz);
                            varying |= (*a - dz).abs() > 0.05 * unit;
                        }
                    }
                }
            }
        }
    }
    if varying {
        moment.try_normalize()
    } else {
        None
    }
}

fn height(s: Span, face: usize) -> f32 {
    if face == 0 {
        s.lo
    } else {
        s.hi
    }
}

// Test the continuation of a slope or the reversal of a rounded crest.
// At a shoulder, the neighbouring slopes are both close to zero.
fn continues(d: f32, before: Option<f32>, after: Option<f32>, pitch: f32) -> bool {
    let a = d.abs();
    if a < 0.06 * pitch {
        return true;
    }
    // A stair pair can agree on just one side. A genuinely steep ramp
    // continues through both neighbours at comparable inclination.
    if a > 2.5 * pitch {
        return [before, after]
            .iter()
            .all(|s| s.is_some_and(|q| (q - d).abs() < 0.55 * a));
    }
    if let (Some(l), Some(r)) = (before, after) {
        if (l.abs() + r.abs()) > a && (0.5 * (l + r) - d).abs() < 0.35 * a + 0.36 * pitch {
            return true;
        }
    }
    [before, after]
        .into_iter()
        .flatten()
        .any(|q| (q - d).abs() < 0.5 * a + 0.13 * pitch && (q * d > 0. || a < 0.18 * pitch))
}
fn corner(s: &Stock, x: usize, y: usize, columns: [&[Span]; 4], layer: usize) -> [Knot; 2] {
    let split = [Knot::SPLIT; 2];
    let count = columns[0].len();
    let cells = columns.map(|c| c[layer]);
    let [a, b, c, d] = cells;
    let lower = a.lo.max(b.lo).max(c.lo).max(d.lo);
    let upper = a.hi.min(b.hi).min(c.hi).min(d.hi);
    if lower >= upper {
        return split;
    }
    std::array::from_fn(|face| {
        let h = cells.map(|p| height(p, face));
        let up = if face == 0 { -1. } else { 1. };
        if h[0] == h[1] && h[0] == h[2] && h[0] == h[3] {
            return Knot {
                z: h[0],
                normal: Vec3::Z * up,
                index: NONE,
            };
        }
        let sample = |i: usize, j: usize| {
            let column = s.cell(i, j);
            (column.len() == count).then(|| height(column[layer], face))
        };
        for i in 0..2 {
            let dx = h[2 * i + 1] - h[2 * i];
            if dx.abs() >= 0.06 * s.step.x
                && !continues(
                    dx,
                    sample(x.wrapping_sub(2), y - 1 + i).map(|v| h[2 * i] - v),
                    sample(x + 1, y - 1 + i).map(|v| v - h[2 * i + 1]),
                    s.step.x,
                )
            {
                return Knot::SPLIT;
            }
            let dy = h[i + 2] - h[i];
            if dy.abs() >= 0.06 * s.step.y
                && !continues(
                    dy,
                    sample(x - 1 + i, y.wrapping_sub(2)).map(|v| h[i] - v),
                    sample(x - 1 + i, y + 1).map(|v| v - h[i + 2]),
                    s.step.y,
                )
            {
                return Knot::SPLIT;
            }
        }
        let z = (h[0] + h[1] + h[2] + h[3]) * 0.25;
        if face == 0 && z >= upper || face == 1 && z <= lower {
            return Knot::SPLIT;
        }
        let dx = ((h[1] - h[0]) + (h[3] - h[2])) / (2. * s.step.x);
        let dy = ((h[2] - h[0]) + (h[3] - h[1])) / (2. * s.step.y);
        Knot {
            z,
            normal: vec3(-dx, -dy, 1.).normalize() * up,
            index: NONE,
        }
    })
}

impl Patch {
    pub(super) fn build(s: &Stock, x0: usize, y0: usize) -> Option<Self> {
        let x1 = (x0 + TILE).min(s.cols);
        let y1 = (y0 + TILE).min(s.rows);
        // Retain the old run-length optimization for undisturbed stock.
        let first = s.cell(x0, y0);
        if (first.is_empty() || x0 > 0 && y0 > 0 && x1 < s.cols && y1 < s.rows)
            && (y0.saturating_sub(1)..=(y1.min(s.rows - 1))).all(|y| {
                (x0.saturating_sub(1)..=(x1.min(s.cols - 1))).all(|x| s.cell(x, y) == first)
            })
        {
            return None;
        }
        let mut knots = vec![[Knot::SPLIT; 2]; STRIDE * STRIDE];
        let mut stacks = Vec::new();
        for y in y0.max(1)..=y1.min(s.rows - 1) {
            for x in x0.max(1)..=x1.min(s.cols - 1) {
                let i = (y - y0) * STRIDE + (x - x0);
                let cells = [
                    s.cell(x - 1, y - 1),
                    s.cell(x, y - 1),
                    s.cell(x - 1, y),
                    s.cell(x, y),
                ];
                let count = cells[0].len();
                if count == 0 || cells[1..].iter().any(|col| col.len() != count) {
                    continue;
                }
                if count == 1 {
                    knots[i] = corner(s, x, y, cells, 0);
                    continue;
                }
                // Only pair layers when BOTH solid intervals and intervening
                // voids overlap in all four columns. Never interpolate across
                // a blind end, a closing web or two staggered side pockets.
                if !(0..count).all(|k| {
                    let lower = cells
                        .iter()
                        .map(|c| c[k].lo)
                        .fold(f32::NEG_INFINITY, f32::max);
                    let upper = cells.iter().map(|c| c[k].hi).fold(f32::INFINITY, f32::min);
                    lower < upper
                        && (k == 0
                            || cells
                                .iter()
                                .map(|c| c[k - 1].hi)
                                .fold(f32::NEG_INFINITY, f32::max)
                                < cells.iter().map(|c| c[k].lo).fold(f32::INFINITY, f32::min))
                }) {
                    continue;
                }
                if stacks.is_empty() {
                    stacks.resize(STRIDE * STRIDE, 0);
                }
                stacks[i] = knots.len();
                for k in 0..count {
                    knots.push(corner(s, x, y, cells, k));
                }
            }
        }
        Some(Self {
            x0,
            y0,
            knots,
            stacks,
            lips: Vec::new(),
        })
    }

    pub(super) fn contact_edges(&mut self, s: &Stock, g: &super::contour::Grid) {
        for (i, edge) in g.0.iter().enumerate() {
            if edge.high - edge.low < 2.5 * s.step.max_element() || self.knots[i][1].shared() {
                continue;
            }
            let (x, y) = (self.x0 + i % STRIDE, self.y0 + i / STRIDE);
            let split = (edge.low + edge.high) * 0.5;
            let lips = [edge.low, edge.high].map(|h| fit_lip(s, x, y, edge.xy, h, split));
            if lips.iter().any(Option::is_some) {
                if self.lips.is_empty() {
                    self.lips.resize(STRIDE * STRIDE, [None; 2]);
                }
                self.lips[i] = lips;
            }
        }
    }

    fn lip(&self, index: usize, face: usize, z: f32) -> Option<Lip> {
        if face == 0 {
            return None;
        }
        self.lips
            .get(index)?
            .iter()
            .flatten()
            .copied()
            .find(|p| p.applies(z))
    }

    pub(super) fn corners(&self, x: usize, y: usize, layer: usize, count: usize) -> Corners {
        let i = (y - self.y0) * STRIDE + (x - self.x0);
        let ids = [i, i + 1, i + STRIDE + 1, i + STRIDE];
        if count == 1 || self.stacks.is_empty() {
            return Corners(ids);
        }
        Corners(ids.map(|id| {
            let start = self.stacks[id];
            if start == 0 {
                id
            } else {
                start + layer
            }
        }))
    }

    pub(super) fn normal(&self, ids: Corners, face: usize) -> Vec3 {
        let mut ns = Vec3::ZERO;
        for k in ids.0 {
            ns += self.knots[k][face].normal;
        }
        let axis = if face == 0 { -Vec3::Z } else { Vec3::Z };
        ns.try_normalize().unwrap_or(axis)
    }

    pub(super) fn cap(
        &mut self,
        m: &mut Mesh,
        ids: Corners,
        points: [Vec3; 4],
        center: Vec3,
        face: usize,
        lip_normal: Option<Vec3>,
    ) {
        let n = lip_normal.unwrap_or_else(|| self.normal(ids, face));
        let mut ring = [0; 4];
        for i in 0..4 {
            let k = &mut self.knots[ids.0[i]][face];
            if k.index == NONE {
                let index = m.vertices.len() as u32;
                if k.shared() {
                    m.vertex(points[i].with_z(k.z), k.normal, AL, 0.);
                    k.index = index;
                } else {
                    let (z, n) = self
                        .lip(ids.0[i], face, center.z)
                        .map_or((center.z, n), |p| (p.z, p.normal));
                    m.vertex(points[i].with_z(z), n, AL, 0.);
                }
                ring[i] = index;
            } else {
                ring[i] = k.index;
            }
        }
        if face == 0 {
            ring.reverse();
        }
        let [a, b, c, d] = ring;
        if points[0].x == points[3].x
            && points[1].x == points[2].x
            && points[0].y == points[1].y
            && points[2].y == points[3].y
            && ring
                .iter()
                .all(|&idx| m.vertices[idx as usize].p[2] == center.z)
        {
            m.indices.extend([a, b, c, a, c, d]);
        } else {
            let o = m.vertices.len() as u32;
            m.vertex(center, n, AL, 0.);
            m.indices.extend([a, b, o, b, c, o, c, d, o, d, a, o]);
        }
    }

    // A wall ends on the very same pair of corner heights as the caps.
    // If the endpoints coincide, do not emit an interior micro-wall.
    pub(super) fn wall(
        &self,
        ids: Corners,
        side: usize,
        z0: f32,
        z1: f32,
        f0: usize,
        f1: usize,
    ) -> [[f32; 2]; 2] {
        let ab = [[0, 3], [2, 1], [1, 0], [3, 2]][side];
        ab.map(|i| {
            let knots = self.knots[ids.0[i]];
            let get = |f: usize, z: f32| {
                if knots[f].shared() {
                    knots[f].z
                } else {
                    self.lip(ids.0[i], f, z).map_or(z, |p| p.z)
                }
            };
            [get(f0, z0), get(f1, z1)]
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn side_groove_normals_follow_the_upper_and_lower_lips() {
        let mut s = Stock::new(&crate::program::Setup {
            width: 12.,
            depth: 12.,
            height: 12.,
            pitch: 0.2,
            round: false,
            ..Default::default()
        });
        // Cylindrical Ø8 side cut, tip tangent to the middle of a column.
        s.fill(|i, _, c| {
            let x = (i as f32 - 28.) * 0.2;
            if (0.0..4.).contains(&x) {
                let dz = (16. - (4. - x).powi(2)).sqrt();
                if dz > 0. {
                    c.push(Span::new(-12., -6. - dz));
                    c.push(Span::new(-6. + dz, 0.));
                    return Ok(());
                }
            }
            c.push(Span::new(-12., 0.));
            Ok(())
        })
        .unwrap();
        for k in 0..=4 {
            let dx = 4. - 0.2 * k as f32;
            let dz = (16. - dx * dx).sqrt();
            for sign in [-1., 1.] {
                let n = groove_normal(&s, 28 + k, 30, -6. + sign * dz).unwrap();
                assert!(
                    n.dot(vec3(dx, 0., -sign * dz) / 4.) > 0.985,
                    "{k} {sign} {n}"
                );
            }
        }
        assert_eq!(groove_normal(&s, 30, 30, 0.), None);
    }

    #[test]
    fn chamfer_ends_at_contact_without_crossing_the_shoulder() {
        let mut s = Stock::new(&crate::program::Setup {
            width: 8.,
            depth: 8.,
            height: 8.,
            pitch: 0.25,
            round: false,
            ..Default::default()
        });
        s.fill(|x, _, c| {
            let h = if x < 16 {
                -2.0 - (x as f32 - 15.5) * 0.25
            } else {
                -5.
            };
            c.push(Span::new(-8., h.min(0.)));
            Ok(())
        })
        .unwrap();
        // Last measured point is at -0.125. The cutter edge is at +0.07.
        let lip = fit_lip(&s, 16, 16, glam::vec2(0.07, 0.), -1.875, -3.5).unwrap();
        assert!((lip.z + 2.07).abs() < 0.0001);
        assert!(!lip.applies(-5.));
        assert_eq!(s.top(15, 16), Some(-1.875));
    }

    #[test]
    fn adjoining_rocker_shoulders_are_not_a_ramp() {
        // At the D30 boss two tall risers have similar height, but the
        // continuation on the other side is a nearly flat tool mark.
        assert!(!continues(2., Some(0.2), Some(2.146), 0.25));
        assert!(!continues(2.182, Some(2.), Some(0.102), 0.25));
        assert!(continues(2., Some(2.05), Some(1.89), 0.25));
    }

    #[test]
    fn a_rounded_crest_has_continuous_curvature_even_where_the_slope_reverses() {
        // Equal second differences on the two sides of an off-centre maximum.
        assert!(continues(0.055, Some(0.195), Some(-0.085), 0.125));
        assert!(!continues(0.055, Some(0.), Some(0.), 0.125));
        assert!(!continues(-0.125, Some(0.), Some(0.), 0.125));
    }
}
