//! Subcell side contours from accepted cutter sweeps. The measured columns
//! determine topology. Two transverse contacts on their dual square locate
//! each wall vertex without ever consulting the target part.
use crate::{
    program::{Motion, Point, Setup},
    sim::Simulation,
    stock::TILE,
    sweep::{Span, Sweep},
};
use glam::{vec2, vec3, Vec2, Vec3};
use rayon::prelude::*;
use std::sync::Mutex;

const CELL: usize = 8;
#[derive(Clone, Copy)]
struct Leaf {
    lo: Vec3,
    hi: Vec3,
    move_idx: u32,
    tube: Tube,
}
impl Leaf {
    fn new(i: usize, lo: Vec3, hi: Vec3, tube: Tube) -> Self {
        Self {
            lo,
            hi,
            move_idx: i as u32,
            tube,
        }
    }
}
fn cutting(m: &Motion) -> bool {
    (1..=3).contains(&m.kind) && m.rpm > 0.
}
fn sweeps(setup: &Setup, m: &Motion, to: Point, mut f: impl FnMut(Sweep)) {
    let t = &setup.tools[m.tool];
    f(Sweep::cutter(m.from, to, t));
    if m.from.axis().distance_squared(to.axis()) > 1e-12 {
        f(Sweep::cutter(m.from, m.from, t));
        f(Sweep::cutter(to, to, t));
    }
}

/// 2D spatial cell grid over time-ordered cutting sweeps. Each cell stores
/// ascending leaf indices so a corner query only touches local moves in [first, last).
pub(crate) struct Index {
    leaves: Vec<Leaf>,
    cells: Vec<Vec<u32>>,
    origin: Vec2,
    inv_cell: Vec2,
    gx: usize,
    gy: usize,
    // One writer per visible tile. Each tile owns its halo, so parallel
    // meshing never waits for a neighbour to finish a cursor update.
    history: Vec<Mutex<Vec<Contact>>>,
}
#[derive(Clone, Copy, Default)]
struct Contact {
    z: f32,
    mask: u8,
    next: u32,
    fraction: [f32; 2],
}
// Tilted long flutes occupy very little of their axis-aligned box.
// Enclose every accepted pose in a tube about the midpoint axis.
#[derive(Clone, Copy)]
struct Tube {
    origin: Vec3,
    axis: Vec3,
    radius2: f32,
}
impl Tube {
    #[inline]
    fn covers(&self, p: Vec3) -> bool {
        (p - self.origin).cross(self.axis).length_squared() <= self.radius2
    }
}
impl Index {
    pub(crate) fn new(sim: &Simulation) -> Self {
        let floor = sim.stock.floor;
        let pad = sim.stock.step.length() * 0.501 + 0.002;
        let leaves: Vec<Leaf> = sim
            .program
            .moves
            .par_iter()
            .enumerate()
            .filter_map(|(i, m)| {
                if !cutting(m) {
                    return None;
                }
                let mut lo = Vec3::splat(f32::INFINITY);
                let mut hi = Vec3::splat(f32::NEG_INFINITY);
                let origin = (m.from.pos + m.to.pos) * 0.5;
                let mut axis = Vec3::ZERO;
                let mut radius = 0.0f32;
                sweeps(&sim.setup, m, m.to, |s| {
                    lo = lo.min(s.min);
                    hi = hi.max(s.max);
                    if axis == Vec3::ZERO {
                        axis = s.axis;
                    }
                    let a = s.start - origin;
                    let d = s.axis * s.len;
                    for p in [a, a + d, a + s.delta, a + d + s.delta] {
                        radius = radius.max(p.cross(axis).length() + s.r);
                    }
                });
                lo -= Vec3::splat(0.0002);
                hi += Vec3::splat(0.0002);
                if lo.z < 0. && hi.z > floor {
                    let tube = Tube {
                        origin,
                        axis,
                        radius2: (radius + pad).powi(2),
                    };
                    Some(Leaf::new(i, lo, hi, tube))
                } else {
                    None
                }
            })
            .collect();

        let gx = sim.stock.cols.div_ceil(CELL).max(1);
        let gy = sim.stock.rows.div_ceil(CELL).max(1);
        let origin = sim.stock.origin;
        let cell_size = sim.stock.step * CELL as f32;
        let inv_cell = Vec2::ONE / cell_size;
        let q_pad = sim.stock.step * 0.502;
        // Count per-cell entries first, then fill exact capacities to avoid reallocation.
        let mut cells = vec![Vec::<u32>::new(); gx * gy];
        let mut counts = vec![0u32; gx * gy];
        for leaf in &leaves {
            let l = ((leaf.lo.truncate() - q_pad - origin) * inv_cell)
                .floor()
                .as_ivec2();
            let h = ((leaf.hi.truncate() + q_pad - origin) * inv_cell)
                .floor()
                .as_ivec2();
            let x0 = l.x.clamp(0, gx as i32 - 1) as usize;
            let x1 = h.x.clamp(0, gx as i32 - 1) as usize;
            let y0 = l.y.clamp(0, gy as i32 - 1) as usize;
            let y1 = h.y.clamp(0, gy as i32 - 1) as usize;
            for y in y0..=y1 {
                let row = y * gx;
                for x in x0..=x1 {
                    counts[row + x] += 1;
                }
            }
        }
        for (c, &n) in cells.iter_mut().zip(&counts) {
            c.reserve_exact(n as usize);
        }
        for (lid, leaf) in leaves.iter().enumerate() {
            let l = ((leaf.lo.truncate() - q_pad - origin) * inv_cell)
                .floor()
                .as_ivec2();
            let h = ((leaf.hi.truncate() + q_pad - origin) * inv_cell)
                .floor()
                .as_ivec2();
            let x0 = l.x.clamp(0, gx as i32 - 1) as usize;
            let x1 = h.x.clamp(0, gx as i32 - 1) as usize;
            let y0 = l.y.clamp(0, gy as i32 - 1) as usize;
            let y1 = h.y.clamp(0, gy as i32 - 1) as usize;
            for y in y0..=y1 {
                let row = y * gx;
                for x in x0..=x1 {
                    cells[row + x].push(lid as u32);
                }
            }
        }
        let history = (0..sim.stock.nx * sim.stock.ny)
            .map(|_| Mutex::default())
            .collect();
        Self {
            leaves,
            cells,
            origin,
            inv_cell,
            gx,
            gy,
            history,
        }
    }
    fn visit(&self, q: &Query, f: &mut impl FnMut(usize)) {
        let c = ((q.at.truncate() - self.origin) * self.inv_cell)
            .floor()
            .as_ivec2();
        let cx = c.x.clamp(0, self.gx as i32 - 1) as usize;
        let cy = c.y.clamp(0, self.gy as i32 - 1) as usize;
        let bucket = &self.cells[cy * self.gx + cx];
        let start = bucket.partition_point(|&lid| self.leaves[lid as usize].move_idx < q.first);
        for &lid in &bucket[start..] {
            let leaf = &self.leaves[lid as usize];
            if leaf.move_idx >= q.last {
                break;
            }
            if leaf.lo.cmpgt(q.hi).any() || leaf.hi.cmplt(q.lo).any() {
                continue;
            }
            if leaf.tube.covers(q.at) {
                f(leaf.move_idx as usize);
            }
        }
    }
}
struct Query {
    at: Vec3,
    lo: Vec3,
    hi: Vec3,
    first: u32,
    last: u32,
}

/// A cutter can change an edge between samples without changing either
/// column. Invalidate that area even when the stock tiles are shared.
#[derive(Clone, Copy)]
pub(crate) struct Cursor {
    next: usize,
    point: Point,
}
impl Cursor {
    pub fn new(sim: &Simulation) -> Self {
        Self {
            next: sim.next,
            point: sim.current_point(),
        }
    }
    pub fn add_tiles(self, sim: &Simulation, other: Self, dirty: &mut Vec<usize>) {
        let stock = &sim.stock;
        let count = stock.nx * stock.ny;
        if dirty.len() == count
            || self.next == other.next
                && self.point.pos == other.point.pos
                && self.point.a == other.point.a
                && self.point.c == other.point.c
        {
            return;
        }
        let (a, b) = if self.next < other.next {
            (self, other)
        } else {
            (other, self)
        };
        if b.next - a.next > 4096 || sim.program.flip.is_some_and(|i| a.next <= i && i < b.next) {
            *dirty = (0..count).collect();
            return;
        }
        let mut touched = vec![false; count];
        let mut mark = |s: Sweep| {
            if s.min.z >= 0. || s.max.z <= stock.floor {
                return;
            }
            let tile = |p: Vec2| {
                ((p - stock.origin) / stock.step / TILE as f32)
                    .floor()
                    .as_ivec2()
            };
            let lo = tile(s.min.truncate() - stock.step * 5.);
            let hi = tile(s.max.truncate() + stock.step * 5.);
            for y in lo.y.max(0)..=hi.y.min(stock.ny as i32 - 1) {
                for x in lo.x.max(0)..=hi.x.min(stock.nx as i32 - 1) {
                    touched[y as usize * stock.nx + x as usize] = true;
                }
            }
        };
        for i in a.next..(b.next + 1).min(sim.program.moves.len()) {
            let mut m = sim.program.moves[i];
            if !cutting(&m) {
                continue;
            }
            let to = if i == b.next { b.point } else { m.to };
            if i == a.next {
                if m.from.a == m.to.a && m.from.c == m.to.c {
                    m.from = a.point;
                } else {
                    // The midpoint orientation of a partial rotation changes
                    // the whole sweep, including its previously drawn prefix.
                    sweeps(&sim.setup, &m, a.point, &mut mark);
                }
            }
            sweeps(&sim.setup, &m, to, &mut mark);
        }
        for i in dirty.drain(..) {
            touched[i] = true;
        }
        dirty.extend(
            touched
                .into_iter()
                .enumerate()
                .filter_map(|(i, hit)| hit.then_some(i)),
        );
    }
}

pub(crate) struct Frame<'a> {
    index: &'a Index,
    sim: &'a Simulation,
    partial: smallvec::SmallVec<[Sweep; 1]>,
}
impl<'a> Frame<'a> {
    pub(crate) fn new(index: &'a Index, sim: &'a Simulation, point: Point) -> Self {
        let mut partial = smallvec::SmallVec::new();
        if let Some(m) = sim.program.moves.get(sim.next).filter(|m| cutting(m)) {
            sweeps(&sim.setup, m, point, |s| partial.push(s));
        }
        Self {
            index,
            sim,
            partial,
        }
    }
    fn sample(&self, center: Vec2, z: f32, mask: u8, rays: &mut [Ray; 2], cache: &mut Contact) {
        let sim = self.sim;
        let hi = sim.next as u32;
        let flip = sim.program.flip.filter(|&f| f < sim.next).unwrap_or(0) as u32;
        let extent = (sim.stock.step * 0.501).extend(0.0002);
        let p = center.extend(z);
        let turn = |v: Vec3| vec3(v.x, -v.y, -v.z);
        let shift = Vec3::Z * sim.stock.floor;
        let resume = cache.next <= hi && cache.next > flip && cache.z == z && cache.mask == mask;
        let first = if resume {
            for (r, t) in rays.iter_mut().zip(cache.fraction) {
                r.fraction = t;
            }
            cache.next
        } else {
            flip
        };
        let mut cast = |s: Sweep| {
            for r in rays.iter_mut() {
                r.intersect(&s, z)
            }
        };
        for &(first, last, reverse) in
            &[(first, hi, false), (0, if resume { 0 } else { flip }, true)]
        {
            if first == last {
                continue;
            }
            let at = if reverse { turn(p) + shift } else { p };
            let q = Query {
                at,
                lo: at - extent,
                hi: at + extent,
                first,
                last,
            };
            self.index.visit(&q, &mut |i| {
                let m = &sim.program.moves[i];
                sweeps(&sim.setup, m, m.to, |mut s| {
                    if reverse {
                        s.start = turn(s.start) + shift;
                        s.axis = turn(s.axis);
                        s.delta = turn(s.delta);
                        let (a, b) = (turn(s.min) + shift, turn(s.max) + shift);
                        s.min = a.min(b);
                        s.max = a.max(b);
                    }
                    cast(s);
                });
            })
        }
        // Never cache a partial sweep. Its contact can disappear when
        // rewinding within the same move or changing rotary orientation.
        *cache = Contact {
            z,
            mask,
            next: hi,
            fraction: rays.map(|r| r.fraction),
        };
        for s in &self.partial {
            for ray in rays.iter_mut() {
                ray.intersect(s, z)
            }
        }
    }
}

/// Directed from an occupied centre to an empty neighbour.
#[derive(Clone, Copy, Default)]
struct Ray {
    a: Vec2,
    b: Vec2,
    fraction: f32,
}
impl Ray {
    fn new(a: Vec2, b: Vec2) -> Self {
        Self {
            a,
            b,
            fraction: f32::INFINITY,
        }
    }
    fn hit(&mut self, span: Span) {
        let x = self.a.x != self.b.x;
        let a = if x { self.a.x } else { self.a.y };
        let b = if x { self.b.x } else { self.b.y };
        let h = if b > a { span.lo } else { span.hi };
        let t = (h - a) / (b - a);
        if (-0.001..=1.001).contains(&t) {
            self.fraction = self.fraction.min(t.clamp(0., 1.));
        }
    }
    fn intersect(&mut self, s: &Sweep, z: f32) {
        let seg_b = if self.fraction < 1.0 {
            self.a.lerp(self.b, self.fraction)
        } else {
            self.b
        };
        if z < s.min.z
            || z > s.max.z
            || self.a.min(seg_b).cmpgt(s.max.truncate()).any()
            || self.a.max(seg_b).cmplt(s.min.truncate()).any()
        {
            return;
        }
        let x = self.a.x != self.b.x;
        let dir = |p: Vec3| {
            if x {
                vec3(p.y, p.z, p.x)
            } else {
                vec3(p.x, p.z, p.y)
            }
        };
        let side = Sweep {
            start: dir(s.start),
            delta: dir(s.delta),
            axis: dir(s.axis),
            min: dir(s.min),
            max: dir(s.max),
            ..*s
        };
        if let Some(span) = side.intersect(dir(self.a.extend(z)).truncate()) {
            self.hit(span);
        }
    }
    fn point(self) -> Vec2 {
        self.a.lerp(self.b, self.fraction)
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Offset {
    pub xy: Vec2,
    pub normal: Vec2,
    pub(super) low: f32,
    pub(super) high: f32,
}

fn corner(frame: &Frame<'_>, x: usize, y: usize, cache: &mut Contact) -> Offset {
    let s = &frame.sim.stock;
    let default = Offset::default();
    let rim = x == 0 || x == s.cols || y == 0 || y == s.rows;
    if rim && (frame.sim.custom || (x == 0 || x == s.cols) && (y == 0 || y == s.rows)) {
        return default;
    }
    let cells = [
        s.cell(x.wrapping_sub(1), y.wrapping_sub(1)),
        s.cell(x, y.wrapping_sub(1)),
        s.cell(x, y),
        s.cell(x.wrapping_sub(1), y),
    ];
    if cells.iter().skip(1).all(|&c| c == cells[0]) {
        return default;
    }
    let mut levels = smallvec::SmallVec::<[f32; 8]>::new();
    for c in cells {
        for p in c {
            levels.push(p.lo);
            levels.push(p.hi)
        }
    }
    levels.sort_unstable_by(f32::total_cmp);
    // At a chamfer or an undercut the neighbouring columns may have
    // different numbers of intervals. Choose the tallest exposed side.
    // All ends of the same vertical edge follow it, retaining the full
    // interval list and exactly the original thickness of each layer.
    let mut mask = 0;
    let mut z = 0.;
    let mut band = [0.; 2];
    let mut best = 0.;
    for pair in levels.windows(2) {
        let h = pair[1] - pair[0];
        if h < s.step.max_element() * 1.25 {
            continue;
        }
        let mid = 0.5 * (pair[1] + pair[0]);
        let mut bits = 0;
        for (i, c) in cells.iter().enumerate() {
            if c.iter().any(|p| p.lo < mid && p.hi > mid) {
                bits |= 1 << i
            }
        }
        if bits == 0 || bits == 15 {
            continue;
        }
        // When the foot fillet and the straight side are almost equally
        // tall, prefer the upper band. Stay clear of the tool nose at
        // the base of a shoulder even when it shares a column with it.
        if h + s.step.max_element() >= best {
            best = best.max(h);
            mask = bits;
            band = [pair[0], pair[1]];
            z = mid + 0.125 * h
        }
    }
    if mask == 0 || mask == 5 || mask == 10 {
        return default;
    }
    let center = s.origin + vec2(x as f32, y as f32) * s.step;
    // Mirror the outside sample for an edge of the original blank.
    // The outer half-cell can still be cut without losing its centre.
    let west = if x == 0 {
        s.origin.x - s.step.x * 0.5
    } else {
        s.center(x - 1, y).x
    };
    let south = if y == 0 {
        s.origin.y - s.step.y * 0.5
    } else {
        s.center(x, y - 1).y
    };
    let pts = [
        vec2(west, south),
        vec2(s.center(x, y).x, south),
        s.center(x, y),
        vec2(west, s.center(x, y).y),
    ];
    let mut rays = [Ray::default(); 2];
    for i in 0..4 {
        let j = (i + 1) % 4;
        let inside = |k: usize| mask & (1 << k) != 0;
        if inside(i) != inside(j) {
            if inside(i) {
                rays[0] = Ray::new(pts[i], pts[j])
            } else {
                rays[1] = Ray::new(pts[j], pts[i])
            }
        }
    }
    if s.round && !frame.sim.custom {
        for ray in &mut rays {
            let v = if ray.a.x != ray.b.x { ray.a.y } else { ray.a.x };
            let d = (s.origin.x * s.origin.x - v * v).max(0.).sqrt();
            if ray.b.length() >= -s.origin.x {
                // The outside of the blank is empty. We leave the
                // material interval here, whereas a cut enters a void.
                let edge = if ray.b.x > ray.a.x || ray.b.y > ray.a.y {
                    d
                } else {
                    -d
                };
                ray.hit(Span::new(edge, edge))
            }
        }
    } else if rim {
        for ray in &mut rays {
            let edge = if ray.a.x != ray.b.x {
                center.x
            } else {
                center.y
            };
            ray.hit(Span::new(edge, edge));
        }
    }
    frame.sample(center, z, mask, &mut rays, cache);
    if !rays.iter().all(|r| r.fraction.is_finite()) {
        return default;
    }
    let [a, b] = rays.map(Ray::point);
    let mut n = (b - a).perp().normalize_or_zero();
    let out = rays[0].b - rays[0].a + rays[1].b - rays[1].a;
    if n.dot(out) < 0. {
        n = -n
    }
    if n == Vec2::ZERO {
        n = out.normalize_or_zero()
    }
    // The dual-edge midpoint is strictly between the four measured
    // centres. Leave a narrow margin for near-tangent contacts.
    let limit = s.step * 0.495;
    Offset {
        xy: ((a + b) * 0.5 - center).clamp(-limit, limit),
        normal: n,
        low: band[0],
        high: band[1],
    }
}

pub(super) struct Grid(pub(super) Vec<Offset>);
impl Grid {
    pub fn build(frame: &Frame<'_>, x0: usize, y0: usize, shade: bool) -> Self {
        const R: usize = 3;
        const STRIDE: usize = TILE + 1 + 2 * R;
        let mut values = vec![Offset::default(); (TILE + 1) * (TILE + 1)];
        let stock = &frame.sim.stock;
        let mut nearby = vec![Offset::default(); STRIDE * STRIDE];
        let halo = if shade { R } else { 0 };
        let tile = y0 / TILE * stock.nx + x0 / TILE;
        let mut history = shade.then(|| frame.index.history[tile].lock().unwrap());
        if let Some(h) = &mut history {
            h.resize(STRIDE * STRIDE, Contact::default());
        }
        for y in y0.saturating_sub(halo)..=(y0 + TILE + halo).min(stock.rows) {
            for x in x0.saturating_sub(halo)..=(x0 + TILE + halo).min(stock.cols) {
                let i = (y + R - y0) * STRIDE + (x + R - x0);
                let mut scratch = Contact::default();
                let contact = history.as_mut().map_or(&mut scratch, |h| &mut h[i]);
                nearby[i] = corner(frame, x, y, contact);
            }
        }
        for y in y0..=(y0 + TILE).min(stock.rows) {
            for x in x0..=(x0 + TILE).min(stock.cols) {
                let base = (y - y0) * STRIDE + (x - x0);
                let mut o = nearby[base + R * STRIDE + R];
                // Blend only lighting normals within the same wall band.
                // Never move a contact, bridge a gap or blur a sharp corner.
                if shade && o.normal != Vec2::ZERO {
                    let mut sum = Vec2::ZERO;
                    for j in 0..=2 * R {
                        for i in 0..=2 * R {
                            let q = nearby[base + j * STRIDE + i];
                            if q.normal.dot(o.normal) < 0.95 || q.low >= o.high || q.high <= o.low {
                                continue;
                            }
                            let d = vec2(i as f32, j as f32) - Vec2::splat(R as f32)
                                + (q.xy - o.xy) / stock.step;
                            if d.dot(o.normal).abs() <= 0.45 {
                                sum += q.normal * (12. - d.length_squared()).max(0.);
                            }
                        }
                    }
                    o.normal = sum.normalize_or_zero();
                }
                values[(y - y0) * (TILE + 1) + x - x0] = o;
            }
        }
        Self(values)
    }
    pub fn cell(&self, x: usize, y: usize) -> [Offset; 4] {
        let i = y % TILE * (TILE + 1) + x % TILE;
        [
            self.0[i],
            self.0[i + 1],
            self.0[i + TILE + 2],
            self.0[i + TILE + 1],
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incremental_replay_matches_cold_contacts_on_partial_moves_and_backtracking() {
        let setup = Setup {
            round: false,
            ..Setup::default()
        };
        let mut sim = Simulation::new(
            setup,
            "G0 Z5\nM3 S4500\nG1 Z-3 F300\nG1 X0.04\nG1 X0.07\nG1 X0.1\nG1 Y3\nG0 Z5\nM30\n",
        )
        .unwrap();
        let index = Index::new(&sim);
        let times: Vec<_> = sim
            .program
            .moves
            .iter()
            .flat_map(|m| [m.start, (m.start + m.end) * 0.5, m.end])
            .collect();
        let mut states = Vec::new();
        for &t in times.iter().chain(times.iter().rev()).chain(times.iter()) {
            let pt = sim.seek(t).point;
            let collect = |idx: &Index| {
                let f = Frame::new(idx, &sim, pt);
                Grid::build(&f, 256, 224, true)
                    .0
                    .into_iter()
                    .map(|o| (o.xy, o.normal))
                    .collect::<Vec<_>>()
            };
            let hot = collect(&index);
            let cold = collect(&Index::new(&sim));
            assert!(hot == cold, "cache mismatch at {t}");
            states.push(hot[24 * (TILE + 1) + 12].0.x);
        }
        assert!(states.iter().any(|&x| x > 0.05));
    }

    #[test]
    fn subpitch_contact_follows_the_cut_and_rewind_between_unchanged_centres() {
        let setup = Setup {
            round: false,
            ..Setup::default()
        };
        let mut sim =
            Simulation::new(setup, "G0 Z5\nM3 S4500\nG1 Z-3 F300\nG1 X0.04\nM30\n").unwrap();
        let index = Index::new(&sim);
        let end = sim
            .program
            .moves
            .iter()
            .find(|m| m.to.pos.x == 0.04)
            .unwrap();
        let start = end.start;
        let time = end.end;
        let observe = |sim: &mut Simulation, t| {
            let point = sim.seek(t).point;
            assert!(sim.blocked.is_none());
            let frame = Frame::new(&index, sim, point);
            let offset = corner(
                &frame,
                sim.stock.cols / 2 + 20,
                sim.stock.rows / 2,
                &mut Contact::default(),
            );
            assert!(offset.normal.x < -0.999);
            (Cursor::new(sim), offset.xy.x)
        };
        let (before, x0) = observe(&mut sim, start);
        let old = sim.stock.clone();
        let (after, x1) = observe(&mut sim, time);
        assert_eq!(old.cell(267, 248), sim.stock.cell(267, 248));
        assert_eq!(old.cell(268, 248), sim.stock.cell(268, 248));
        assert!((x1 - x0 - 0.04).abs() < 1e-5);
        let tile = 248 / TILE * sim.stock.nx + 268 / TILE;
        for (a, b) in [(before, after), (after, before), (before, before)] {
            let mut dirty = vec![];
            b.add_tiles(&sim, a, &mut dirty);
            assert_eq!(dirty.contains(&tile), a.point.pos != b.point.pos);
            assert!(dirty.len() < 12);
        }
        assert_eq!(x0, observe(&mut sim, start).1);
    }

    #[test]
    fn round_blank_uses_the_outer_exit_intersection() {
        let sim = Simulation::new(Setup::default(), "G0 Z5\nM30\n").unwrap();
        let index = Index::new(&sim);
        let frame = Frame::new(&index, &sim, sim.current_point());
        let q = corner(&frame, 423, 424, &mut Contact::default());
        let p = sim.stock.origin + vec2(423., 424.) * sim.stock.step + q.xy;
        assert!((p.length() - 62.).abs() < 0.002);
        assert!(q.normal.dot(p.normalize()) > 0.999);
    }
}
