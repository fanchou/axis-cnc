//! Copy-on-write tiles of vertical solid intervals. Multiple intervals per ray
//! allow lateral cuts and through holes. The same intervals drive STL and GPU meshes.
use crate::{program::*, sweep::*};
use glam::{vec2, Vec2};
use smallvec::SmallVec;
use std::sync::Arc;

pub const TILE: usize = 32;
pub type Column = SmallVec<[Span; 1]>;
type Tile = Vec<Column>;
/// Conservative XY projection of a long tool on the current scan line.
/// Skip empty areas of its axis-aligned box without narrowing the sweep.
struct Strip([(f64, f64, f64, f64); 2]);
impl Strip {
    fn new(s: &Sweep, grid: &Stock) -> Option<Self> {
        if s.axis.z.abs() > 0.995 {
            return None;
        }
        let n = s.axis.truncate().as_dvec2().normalize();
        let start = s.start.truncate().as_dvec2() - grid.origin.as_dvec2() - grid.exact_step * 0.5;
        Some(Self([n, n.perp()].map(|dir| {
            let axis = s.axis.truncate().as_dvec2().dot(dir);
            let r = if s.ball || axis.abs() < 0.5 {
                s.r as f64
            } else {
                s.r as f64 * s.axis.z.abs() as f64
            };
            let len = s.len as f64 * axis;
            let d = s.delta.truncate().as_dvec2().dot(dir);
            let mid = start.dot(dir);
            let lo = mid - r + d.min(0.) + len.min(0.) - 0.001;
            let hi = mid + r + d.max(0.) + len.max(0.) + 0.001;
            (dir.x * grid.exact_step.x, dir.y * grid.exact_step.y, lo, hi)
        })))
    }
    #[inline]
    fn range(&self, y: usize, mut x0: usize, mut x1: usize) -> (usize, usize) {
        for (a, b, lo, hi) in self.0 {
            let v = b * y as f64;
            if a.abs() < 1e-12 {
                continue;
            }
            let l = (lo - v) / a;
            let h = (hi - v) / a;
            x0 = x0.max(l.min(h).floor() as usize);
            x1 = x1.min((l.max(h).ceil() + 1.) as usize);
        }
        (x0, x1)
    }
}
#[derive(Clone)]
pub struct Stock {
    pub cols: usize,
    pub rows: usize,
    pub nx: usize,
    pub ny: usize,
    pub origin: Vec2,
    pub step: Vec2,
    pub(crate) exact_step: glam::DVec2,
    pub initial: f64,
    pub removed: f64,
    pub floor: f32,
    pub round: bool,
    raised: usize,
    max_lower: f32,
    tiles: Vec<Arc<Tile>>,
    tile_max_hi: Vec<f32>,
}
impl Stock {
    /// Rotate the actually cut intervals around X at half stock height.
    /// A vertical ray remains a vertical ray, with endpoints/order reversed.
    pub fn flip_x(&mut self, setup: &Setup) -> Result<(), String> {
        let mut next = Self::new(setup);
        next.fill(|x, y, out| {
            out.extend(
                self.cell(x, self.rows - 1 - y)
                    .iter()
                    .rev()
                    .map(|s| Span::new(self.floor - s.hi, self.floor - s.lo)),
            );
            Ok(())
        })?;
        next.initial = self.initial;
        next.removed = self.removed;
        *self = next;
        Ok(())
    }
    pub fn new(s: &Setup) -> Self {
        let size = vec2(s.width, s.depth);
        let cols = (s.width / s.pitch).ceil() as usize;
        let rows = (s.depth / s.pitch).ceil() as usize;
        let nx = cols.div_ceil(TILE);
        let ny = rows.div_ceil(TILE);
        let exact_step = size.as_dvec2() / glam::dvec2(cols as f64, rows as f64);
        let step = exact_step.as_vec2();
        let origin = -size * 0.5;
        let mut tiles = Vec::with_capacity(nx * ny);
        let mut tile_max_hi = Vec::with_capacity(nx * ny);
        let mut count = 0usize;
        for block in 0..nx * ny {
            let mut tile = vec![Column::new(); TILE * TILE];
            let mut max_hi = f32::NEG_INFINITY;
            for (i, c) in tile.iter_mut().enumerate() {
                let x = block % nx * TILE + i % TILE;
                let y = block / nx * TILE + i / TILE;
                let xy = Self::node(origin, exact_step, x, y);
                if x < cols && y < rows && (!s.round || xy.length() <= s.width * 0.5) {
                    c.push(Span::new(-s.height, 0.));
                    max_hi = 0.;
                    count += 1;
                }
            }
            tiles.push(Arc::new(tile));
            tile_max_hi.push(max_hi);
        }
        Self {
            cols,
            rows,
            nx,
            ny,
            origin,
            step,
            exact_step,
            initial: count as f64 * s.height as f64 * step.x as f64 * step.y as f64,
            removed: 0.,
            floor: -s.height,
            round: s.round,
            raised: 0,
            max_lower: -s.height,
            tiles,
            tile_max_hi,
        }
    }
    pub fn cell(&self, x: usize, y: usize) -> &[Span] {
        if x >= self.cols || y >= self.rows {
            return &[];
        }
        &self.tiles[y / TILE * self.nx + x / TILE][y % TILE * TILE + x % TILE]
    }
    pub fn top(&self, x: usize, y: usize) -> Option<f32> {
        self.cell(x, y).last().map(|s| s.hi)
    }
    pub fn center(&self, x: usize, y: usize) -> Vec2 {
        Self::node(self.origin, self.exact_step, x, y)
    }
    #[inline]
    fn node(origin: Vec2, step: glam::DVec2, x: usize, y: usize) -> Vec2 {
        (origin.as_dvec2() + (glam::dvec2(x as f64, y as f64) + 0.5) * step).as_vec2()
    }
    pub fn changed_tiles(&self, old: Option<&Self>) -> Vec<usize> {
        let mut dirty = vec![false; self.tiles.len()];
        for (i, tile) in self.tiles.iter().enumerate() {
            if old.is_some_and(|q| Arc::ptr_eq(tile, &q.tiles[i])) {
                continue;
            }
            for j in (i / self.nx).saturating_sub(1)..=(i / self.nx + 1).min(self.ny - 1) {
                for k in (i % self.nx).saturating_sub(1)..=(i % self.nx + 1).min(self.nx - 1) {
                    dirty[j * self.nx + k] = true
                }
            }
        }
        dirty
            .into_iter()
            .enumerate()
            .filter_map(|(i, b)| b.then_some(i))
            .collect()
    }
    fn bounds(&self, s: &Sweep) -> (usize, usize, usize, usize) {
        let min = ((s.min.truncate() - self.origin) / self.step)
            .floor()
            .max(Vec2::ZERO);
        let max = ((s.max.truncate() - self.origin) / self.step)
            .ceil()
            .max(Vec2::ZERO);
        (
            min.x as usize,
            (max.x as usize).min(self.cols),
            min.y as usize,
            (max.y as usize).min(self.rows),
        )
    }
    fn hits(&self, s: &Sweep, tolerance: f32) -> bool {
        if s.min.z >= 0. || s.len == 0. && !s.ball {
            return false;
        }
        // A long horizontal spindle can have an AABB which contains the
        // entire billet even while pointing away. Bound by the support
        // function of the *original* blank before visiting any columns.
        if s.axis.z.abs() < 0.99999 {
            let n = s.axis.truncate().normalize();
            let bound = if self.round {
                -self.origin.x
            } else {
                n.abs().dot(-self.origin)
            };
            if s.start.truncate().dot(n) + s.delta.truncate().dot(n).min(0.) - s.r > bound + 0.0001
            {
                return false;
            }
        }
        let (x0, x1, y0, y1) = self.bounds(s);
        if x0 >= x1 || y0 >= y1 {
            return false;
        }
        let strip = Strip::new(s, self);
        let prep = s.prepare();
        let nx = self.nx;
        let origin = self.origin;
        let exact_step = self.exact_step;
        for ty in y0 / TILE..y1.div_ceil(TILE) {
            let y_lo = y0.max(ty * TILE);
            let y_hi = y1.min(ty * TILE + TILE);
            for tx in x0 / TILE..x1.div_ceil(TILE) {
                let block = ty * nx + tx;
                if self.tile_max_hi[block] <= s.min.z {
                    continue;
                }
                let tile = &self.tiles[block];
                let tx_base = tx * TILE;
                let x_tile_lo = x0.max(tx_base);
                let x_tile_hi = x1.min(tx_base + TILE);
                for y in y_lo..y_hi {
                    let (left, right) = strip
                        .as_ref()
                        .map_or((x_tile_lo, x_tile_hi), |b| b.range(y, x_tile_lo, x_tile_hi));
                    let row = (y - ty * TILE) * TILE;
                    for x in left..right {
                        let c = &tile[row + (x - tx_base)];
                        if c.last().is_none_or(|p| p.hi <= s.min.z) {
                            continue;
                        }
                        if let Some(span) = prep.intersect(Self::node(origin, exact_step, x, y)) {
                            // Z0 is exact. At a machined surface allow only floating
                            // point noise when retracing the same edge on a retract.
                            if c.iter()
                                .any(|v| v.overlap(span) > if v.hi == 0. { 0. } else { tolerance })
                            {
                                return true;
                            }
                        }
                    }
                }
            }
        }
        false
    }
    pub fn clip(c: &mut Column, cut: Span) -> f64 {
        let mut total = 0.;
        for j in (0..c.len()).rev() {
            let a = c[j];
            let overlap = a.overlap(cut);
            if overlap <= 0. {
                continue;
            }
            total += overlap as f64;
            if cut.lo > a.lo {
                c[j].hi = cut.lo;
                if cut.hi < a.hi {
                    c.insert(j + 1, Span::new(cut.hi, a.hi));
                }
            } else if cut.hi < a.hi {
                c[j].lo = cut.hi
            } else {
                c.remove(j);
            }
        }
        total
    }
    // Offline inspection only. Index sweeps in toolpath order, then update
    // disjoint tiles concurrently. Batches bound the temporary tile lists.
    pub(crate) fn replay_projection(&mut self, sweeps: &[Sweep]) {
        use rayon::prelude::*;
        let (origin, step, nx, area) = (
            self.origin,
            self.exact_step,
            self.nx,
            self.step.x as f64 * self.step.y as f64,
        );
        let mut tile_z: Vec<(f32, f32)> = self
            .tiles
            .par_iter()
            .map(|tile| {
                let mut lo = f32::INFINITY;
                let mut hi = f32::NEG_INFINITY;
                for c in tile.iter() {
                    if let (Some(first), Some(last)) = (c.first(), c.last()) {
                        lo = lo.min(first.lo);
                        hi = hi.max(last.hi);
                    }
                }
                (lo, hi)
            })
            .collect();

        for batch in sweeps.chunks(32768) {
            let floor = self.floor;
            let ranges: Vec<_> = batch
                .par_iter()
                .map(|s| {
                    let (x0, x1, y0, y1) = self.bounds(s);
                    let active = x0 < x1 && y0 < y1 && s.min.z < 0. && s.max.z > floor;
                    let strip = active.then(|| Strip::new(s, self)).flatten();
                    let prep = active.then(|| s.prepare());
                    (x0, x1, y0, y1, strip, prep)
                })
                .collect();
            let mut bins = vec![Vec::<u32>::new(); self.tiles.len()];
            for (i, (s, &(x0, x1, y0, y1, _, ref prep))) in batch.iter().zip(&ranges).enumerate() {
                if prep.is_none() {
                    continue;
                }
                for ty in y0 / TILE..y1.div_ceil(TILE) {
                    let row = ty * nx;
                    for tx in x0 / TILE..x1.div_ceil(TILE) {
                        let block = row + tx;
                        let (tlo, thi) = tile_z[block];
                        if thi > s.min.z && tlo < s.max.z {
                            bins[block].push(i as u32);
                        }
                    }
                }
            }
            let totals: Vec<f64> = self
                .tiles
                .par_iter_mut()
                .zip(&mut tile_z)
                .zip(&bins)
                .enumerate()
                .map(|(block, ((raw, tz), indices))| {
                    if indices.is_empty() {
                        return 0.;
                    }
                    let (tx, ty) = (block % nx * TILE, block / nx * TILE);
                    let mut total = 0.;
                    let mut modified = false;
                    let mut tile_lo = tz.0;
                    let mut tile_hi = tz.1;
                    for &i in indices {
                        let s = &batch[i as usize];
                        if tile_hi <= s.min.z || tile_lo >= s.max.z {
                            continue;
                        }
                        let (x0, x1, y0, y1, ref strip, ref prep_opt) = ranges[i as usize];
                        let prep = prep_opt.as_ref().unwrap();
                        let (l, r) = (tx.max(x0), (tx + TILE).min(x1));
                        for y in ty.max(y0)..(ty + TILE).min(y1) {
                            let (left, right) = strip.as_ref().map_or((l, r), |b| b.range(y, l, r));
                            let row = (y - ty) * TILE;
                            for x in left..right {
                                let cell_idx = row + x - tx;
                                let col_ref = &raw[cell_idx];
                                if !col_ref.iter().any(|p| p.lo < s.max.z && p.hi > s.min.z) {
                                    continue;
                                }
                                if let Some(cut) = prep.intersect(Self::node(origin, step, x, y)) {
                                    if col_ref.iter().any(|v| v.overlap(cut) > 0.) {
                                        let c = &mut Arc::make_mut(raw)[cell_idx];
                                        total += Self::clip(c, cut);
                                        modified = true;
                                    }
                                }
                            }
                        }
                    }
                    if modified {
                        tile_lo = f32::INFINITY;
                        tile_hi = f32::NEG_INFINITY;
                        for c in raw.iter() {
                            if let (Some(first), Some(last)) = (c.first(), c.last()) {
                                tile_lo = tile_lo.min(first.lo);
                                tile_hi = tile_hi.max(last.hi);
                            }
                        }
                        *tz = (tile_lo, tile_hi);
                    }
                    total
                })
                .collect();
            self.removed += totals.iter().sum::<f64>() * area;
        }
        for (hi_out, (_, hi)) in self.tile_max_hi.iter_mut().zip(&tile_z) {
            *hi_out = *hi;
        }
    }
    pub(crate) fn replay_window_prepped<'a>(
        &mut self,
        cuts: impl Iterator<Item = (&'a Sweep, &'a crate::sweep::PreparedSweep)>,
    ) {
        let nx = self.nx;
        let origin = self.origin;
        let exact_step = self.exact_step;
        let area = self.step.x as f64 * self.step.y as f64;
        let mut total = 0.0_f64;
        let mut dirty = vec![false; self.tiles.len()];
        let mut step_count = 0usize;
        for (s, prep) in cuts {
            if s.min.z >= 0. {
                continue;
            }
            let (x0, x1, y0, y1) = self.bounds(s);
            if x0 >= x1 || y0 >= y1 {
                continue;
            }
            let strip = Strip::new(s, self);
            for ty in y0 / TILE..y1.div_ceil(TILE) {
                let y_lo = y0.max(ty * TILE);
                let y_hi = y1.min(ty * TILE + TILE);
                for tx in x0 / TILE..x1.div_ceil(TILE) {
                    let block = ty * nx + tx;
                    if self.tile_max_hi[block] <= s.min.z {
                        continue;
                    }
                    let tx_base = tx * TILE;
                    let x_tile_lo = x0.max(tx_base);
                    let x_tile_hi = x1.min(tx_base + TILE);
                    let tile_arc = &mut self.tiles[block];
                    for y in y_lo..y_hi {
                        let (left, right) = strip
                            .as_ref()
                            .map_or((x_tile_lo, x_tile_hi), |b| b.range(y, x_tile_lo, x_tile_hi));
                        let row = (y - ty * TILE) * TILE;
                        for x in left..right {
                            let index = row + (x - tx_base);
                            let col_ref = &tile_arc[index];
                            if col_ref.last().is_none_or(|p| p.hi <= s.min.z) {
                                continue;
                            }
                            let Some(cut) = prep.intersect(Self::node(origin, exact_step, x, y))
                            else {
                                continue;
                            };
                            if !col_ref.iter().any(|v| v.overlap(cut) > 0.) {
                                continue;
                            }
                            let c = &mut Arc::make_mut(tile_arc)[index];
                            total += Self::clip(c, cut);
                            dirty[block] = true;
                        }
                    }
                }
            }
            step_count += 1;
            if step_count.is_multiple_of(128) {
                for (block, is_dirty) in dirty.iter_mut().enumerate() {
                    if *is_dirty {
                        *is_dirty = false;
                        self.tile_max_hi[block] = self.tiles[block]
                            .iter()
                            .filter_map(|c| c.last().map(|p| p.hi))
                            .fold(f32::NEG_INFINITY, f32::max);
                    }
                }
            }
        }
        for (block, is_dirty) in dirty.iter().enumerate() {
            if *is_dirty {
                self.tile_max_hi[block] = self.tiles[block]
                    .iter()
                    .filter_map(|c| c.last().map(|p| p.hi))
                    .fold(f32::NEG_INFINITY, f32::max);
            }
        }
        self.removed += total * area;
    }
    fn subtract(
        &mut self,
        s: &Sweep,
        undo: &mut SmallVec<[(usize, usize, Column); 16]>,
        tracking: bool,
    ) {
        if s.min.z >= 0. {
            return;
        }
        let (x0, x1, y0, y1) = self.bounds(s);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let strip = Strip::new(s, self);
        let prep = s.prepare();
        let mut total = 0.0_f64;
        let nx = self.nx;
        let origin = self.origin;
        let exact_step = self.exact_step;
        let floor_eps = self.floor + 1e-5;
        for ty in y0 / TILE..y1.div_ceil(TILE) {
            let y_lo = y0.max(ty * TILE);
            let y_hi = y1.min(ty * TILE + TILE);
            for tx in x0 / TILE..x1.div_ceil(TILE) {
                let block = ty * nx + tx;
                if self.tile_max_hi[block] <= s.min.z {
                    continue;
                }
                let tx_base = tx * TILE;
                let x_tile_lo = x0.max(tx_base);
                let x_tile_hi = x1.min(tx_base + TILE);
                let tile_arc = &mut self.tiles[block];
                for y in y_lo..y_hi {
                    let (left, right) = strip
                        .as_ref()
                        .map_or((x_tile_lo, x_tile_hi), |b| b.range(y, x_tile_lo, x_tile_hi));
                    let row = (y - ty * TILE) * TILE;
                    for x in left..right {
                        let index = row + (x - tx_base);
                        let col_ref = &tile_arc[index];
                        if col_ref.last().is_none_or(|p| p.hi <= s.min.z) {
                            continue;
                        }
                        let xy = Self::node(origin, exact_step, x, y);
                        let Some(cut) = prep.intersect(xy) else {
                            continue;
                        };
                        if !col_ref.iter().any(|v| v.overlap(cut) > 0.) {
                            continue;
                        }
                        let c = &mut Arc::make_mut(tile_arc)[index];
                        if tracking && !undo.iter().any(|&(ux, uy, _)| ux == x && uy == y) {
                            undo.push((x, y, c.clone()));
                        }
                        let before_raised = c.iter().filter(|a| a.lo > floor_eps).count();
                        total += Self::clip(c, cut);
                        let after_raised = c.iter().filter(|a| a.lo > floor_eps).count();
                        self.raised = self.raised + after_raised - before_raised;
                        if let Some(last) = c.last() {
                            self.max_lower = self.max_lower.max(last.lo);
                        }
                    }
                }
            }
        }
        self.removed += total * self.step.x as f64 * self.step.y as f64;
    }
    /// Execute a contiguous prefix of moves in parallel across disjoint 32×32 tiles.
    /// Returns the number of moves committed (`0..=moves.len()`) and appends exact
    /// cumulative removed volumes to `volumes_out`.
    ///
    /// Soundness invariant:
    /// - Cutting removes material monotonically, so any non-cutting / shank / holder /
    ///   spindle / head / G0-guard sweep that clears the pre-batch stock is guaranteed
    ///   to clear the exact in-batch stock at its move index.
    /// - If any move fails mechanical checks or hits pre-batch stock, the batch is
    ///   truncated immediately before that move so the caller runs it sequentially.
    /// - Disjoint tiles apply binned sweeps in strict ascending move order, yielding
    ///   bit-for-bit identical columns and per-move removed volumes.
    /// - If load-path validation fails or a raised span was deleted mid-batch, the
    ///   entire batch rolls back to `backup` and returns `0` for exact sequential replay.
    pub(crate) fn execute_batch(
        &mut self,
        s: &Setup,
        moves: &[Motion],
        max_batch: usize,
        volumes_out: &mut Vec<f64>,
    ) -> usize {
        use rayon::prelude::*;
        if moves.len() < 32 {
            return 0;
        }
        let cap = max_batch.clamp(64, 8192);
        // Stop before FLIP_X, EXCHANGE, DWELL, or parallels breakthrough.
        let limit = moves
            .iter()
            .take(cap)
            .position(|m| m.kind == FLIP_X || m.kind == crate::atc::EXCHANGE || m.kind == 4)
            .unwrap_or_else(|| moves.len().min(cap));
        if limit < 32 {
            return 0;
        }
        let slice = &moves[..limit];

        #[allow(clippy::large_enum_variant)]
        enum MoveCheck {
            ClearAir,
            Cut {
                sweeps: SmallVec<[Sweep; 3]>,
                needs_check: bool,
                breakthrough: bool,
            },
            Sequential,
        }

        // Phase 1: Parallel mechanical + conservative pre-batch collision checks.
        let checks: Vec<MoveCheck> = slice
            .par_iter()
            .map(|m| {
                let to = m.to;
                let parts = bodies(s, m, to);
                if mechanical(s, m.from, to, &parts, s.tools[m.tool].length).is_err() {
                    return MoveCheck::Sequential;
                }
                for (part, _) in &parts[1..] {
                    if self.hits(part, 0.00001) {
                        return MoveCheck::Sequential;
                    }
                }
                let edge = &parts[0].0;
                if m.kind == 0 || m.rpm <= 0. || m.kind > 3 {
                    let along = edge.delta.dot(edge.axis);
                    let axial = (edge.delta - edge.axis * along).length_squared() < 1e-9
                        && (m.from.axis() - to.axis()).length_squared() < 1e-10;
                    let mut guard = *edge;
                    if !axial {
                        let extra = 0.71 * s.pitch + (edge.len + edge.r) * axis_wrap(m.from, to);
                        guard.r += extra;
                        if let Some(n) = guard.nose.as_mut() {
                            n.flat += extra as f64;
                        }
                        if guard.ball {
                            guard.start += guard.axis * extra;
                        }
                        guard.min -= glam::Vec3::splat(extra);
                        guard.max += glam::Vec3::splat(extra * 2.);
                    }
                    if self.hits(&guard, 0.00001) {
                        return MoveCheck::Sequential;
                    }
                    return MoveCheck::ClearAir;
                }
                let t = &s.tools[m.tool];
                if t.profile == Profile::Drill
                    && edge.delta.truncate() != Vec2::ZERO
                    && self.hits(edge, 0.)
                {
                    return MoveCheck::Sequential;
                }
                let breakthrough = s.parallels && edge.min.z <= self.floor;
                let top = m.from.pos.z.min(to.pos.z) + edge.axis.z * t.flute
                    - (1. - edge.axis.z.powi(2)).max(0.).sqrt() * edge.r;
                let needs_check = breakthrough
                    || self.raised > 0 && (edge.min.z <= self.max_lower || edge.axis.z != 1.)
                    || top <= 0.
                    || m.from.a != to.a
                    || m.from.c != to.c && to.a != 0.;
                let mut sweeps = SmallVec::<[Sweep; 3]>::new();
                if edge.min.z < 0. {
                    sweeps.push(*edge);
                }
                if (m.from.axis() - to.axis()).length_squared() > 1e-12 {
                    for p in [m.from, to] {
                        let ep = Sweep::cutter(p, p, t);
                        if ep.min.z < 0. {
                            sweeps.push(ep);
                        }
                    }
                }
                MoveCheck::Cut {
                    sweeps,
                    needs_check,
                    breakthrough,
                }
            })
            .collect();

        let count = checks
            .iter()
            .position(|c| matches!(c, MoveCheck::Sequential))
            .unwrap_or(checks.len());
        if count == 0 {
            return 0;
        }

        let mut sweeps: Vec<(u16, Sweep)> = Vec::with_capacity(count * 2);
        let mut any_check = false;
        let mut any_breakthrough = false;
        for (i, c) in checks[..count].iter().enumerate() {
            if let MoveCheck::Cut {
                sweeps: ms,
                needs_check,
                breakthrough,
            } = c
            {
                any_check |= *needs_check;
                any_breakthrough |= *breakthrough;
                for sw in ms {
                    sweeps.push((i as u16, *sw));
                }
            }
        }
        if sweeps.is_empty() {
            volumes_out.resize(volumes_out.len() + count, self.removed);
            return count;
        }

        let need_undo = any_check || any_breakthrough;
        let saved_raised = self.raised;
        let saved_max_lower = self.max_lower;

        // Phase 2: Prepare sweeps in parallel and bin into disjoint 32×32 tiles.
        let (origin, exact_step, nx, area, floor) = (
            self.origin,
            self.exact_step,
            self.nx,
            self.step.x as f64 * self.step.y as f64,
            self.floor,
        );
        let floor_eps = floor + 1e-5;
        let ranges: Vec<_> = sweeps
            .par_iter()
            .map(|(_, sw)| {
                let (x0, x1, y0, y1) = self.bounds(sw);
                let active = x0 < x1 && y0 < y1 && sw.min.z < 0. && sw.max.z > floor;
                let strip = active.then(|| Strip::new(sw, self)).flatten();
                let prep = active.then(|| sw.prepare());
                (x0, x1, y0, y1, strip, prep)
            })
            .collect();
        let mut bins = vec![Vec::<u32>::new(); self.tiles.len()];
        for (idx, ((_, sw), &(x0, x1, y0, y1, _, ref prep))) in
            sweeps.iter().zip(&ranges).enumerate()
        {
            if prep.is_none() {
                continue;
            }
            for ty in y0 / TILE..y1.div_ceil(TILE) {
                let row = ty * nx;
                for tx in x0 / TILE..x1.div_ceil(TILE) {
                    let block = row + tx;
                    if self.tile_max_hi[block] > sw.min.z {
                        bins[block].push(idx as u32);
                    }
                }
            }
        }

        // Phase 3: Parallel tile-disjoint subtraction in exact move order.
        // Zero tile-level backup clones: only modified columns are saved for rare rollback.
        struct TileOut {
            move_dz: Vec<(u16, f64)>,
            raised_delta: isize,
            max_lower: f32,
            changed: Vec<(usize, usize)>,
            orig_cols: Vec<(u16, Column)>,
            became_empty: bool,
            new_max_hi: Option<f32>,
        }
        let tile_results: Vec<TileOut> = self
            .tiles
            .par_iter_mut()
            .zip(&bins)
            .enumerate()
            .map(|(block, (raw, indices))| {
                if indices.is_empty() {
                    return TileOut {
                        move_dz: Vec::new(),
                        raised_delta: 0,
                        max_lower: f32::NEG_INFINITY,
                        changed: Vec::new(),
                        orig_cols: Vec::new(),
                        became_empty: false,
                        new_max_hi: None,
                    };
                }
                let (tx, ty) = (block % nx * TILE, block / nx * TILE);
                let mut move_dz: Vec<(u16, f64)> = Vec::new();
                let mut raised_delta = 0isize;
                let mut max_lower = f32::NEG_INFINITY;
                let mut changed = Vec::new();
                let mut orig_cols = Vec::new();
                let mut touched_mask = [false; TILE * TILE];
                let mut became_empty = false;
                let mut modified = false;

                for &idx in indices {
                    let (move_idx, ref sw) = sweeps[idx as usize];
                    let (x0, x1, y0, y1, ref strip, ref prep_opt) = ranges[idx as usize];
                    let prep = prep_opt.as_ref().unwrap();
                    let (l, r) = (tx.max(x0), (tx + TILE).min(x1));
                    let mut dz_for_sweep = 0.0_f64;
                    for y in ty.max(y0)..(ty + TILE).min(y1) {
                        let (left, right) = strip.as_ref().map_or((l, r), |b| b.range(y, l, r));
                        let row = (y - ty) * TILE;
                        for x in left..right {
                            let cell_idx = row + (x - tx);
                            let col_ref = &raw[cell_idx];
                            if !col_ref.iter().any(|p| p.lo < sw.max.z && p.hi > sw.min.z) {
                                continue;
                            }
                            let Some(cut) = prep.intersect(Self::node(origin, exact_step, x, y))
                            else {
                                continue;
                            };
                            if !col_ref.iter().any(|v| v.overlap(cut) > 0.) {
                                continue;
                            }
                            if need_undo && !touched_mask[cell_idx] {
                                touched_mask[cell_idx] = true;
                                changed.push((x, y));
                                orig_cols.push((cell_idx as u16, col_ref.clone()));
                            }
                            let c = &mut Arc::make_mut(raw)[cell_idx];
                            let before_r = c.iter().filter(|a| a.lo > floor_eps).count();
                            dz_for_sweep += Self::clip(c, cut);
                            let after_r = c.iter().filter(|a| a.lo > floor_eps).count();
                            raised_delta += after_r as isize - before_r as isize;
                            if let Some(last) = c.last() {
                                max_lower = max_lower.max(last.lo);
                            } else {
                                became_empty = true;
                            }
                            modified = true;
                        }
                    }
                    if dz_for_sweep > 0. {
                        if let Some(last) = move_dz.last_mut() {
                            if last.0 == move_idx {
                                last.1 += dz_for_sweep;
                            } else {
                                move_dz.push((move_idx, dz_for_sweep));
                            }
                        } else {
                            move_dz.push((move_idx, dz_for_sweep));
                        }
                    }
                }
                let new_max_hi = modified.then(|| {
                    raw.iter()
                        .filter_map(|c| c.last().map(|s| s.hi))
                        .fold(f32::NEG_INFINITY, f32::max)
                });
                TileOut {
                    move_dz,
                    raised_delta,
                    max_lower,
                    changed,
                    orig_cols,
                    became_empty,
                    new_max_hi,
                }
            })
            .collect();

        let mut per_move = vec![0.0_f64; count];
        let mut raised_delta = 0isize;
        let mut all_changed = Vec::new();
        let mut any_became_empty = false;
        for (block, tr) in tile_results.iter().enumerate() {
            for &(mi, dz) in &tr.move_dz {
                per_move[mi as usize] += dz;
            }
            raised_delta += tr.raised_delta;
            self.max_lower = self.max_lower.max(tr.max_lower);
            any_became_empty |= tr.became_empty;
            if need_undo && !tr.changed.is_empty() {
                all_changed.extend_from_slice(&tr.changed);
            }
            if let Some(hi) = tr.new_max_hi {
                self.tile_max_hi[block] = hi;
            }
        }
        self.raised = (self.raised as isize + raised_delta) as usize;

        // Phase 4: Exact load-path & parallels support verification (rollback via orig_cols if needed).
        if need_undo && !all_changed.is_empty() {
            // Theorem: if every modified column remains a single span with unchanged bottom `lo`
            // and no 4-neighbor span sat exclusively on the removed top slice `[new_hi, old_hi]`,
            // then no floor seat and no span-overlap edge was removed in the entire graph.
            let nx_grid = self.nx;
            let cols = self.cols;
            let rows = self.rows;
            let edges_preserved = !any_became_empty
                && tile_results.par_iter().enumerate().all(|(block, tr)| {
                    if tr.orig_cols.is_empty() {
                        return true;
                    }
                    let tx = block % nx_grid * TILE;
                    let ty = block / nx_grid * TILE;
                    let tile = &self.tiles[block];
                    for (cell_idx, orig) in &tr.orig_cols {
                        let ci = *cell_idx as usize;
                        let cur = &tile[ci];
                        if orig.len() != cur.len() || cur.is_empty() {
                            return false;
                        }
                        let mut any_shrunk = false;
                        for (o, c) in orig.iter().zip(cur.iter()) {
                            if c.lo != o.lo || c.hi <= c.lo {
                                return false;
                            }
                            if c.hi < o.hi {
                                any_shrunk = true;
                            }
                        }
                        if !any_shrunk {
                            continue;
                        }
                        let x = tx + (ci % TILE);
                        let y = ty + (ci / TILE);
                        for (nx_c, ny_c) in [
                            (x.wrapping_sub(1), y),
                            (x + 1, y),
                            (x, y.wrapping_sub(1)),
                            (x, y + 1),
                        ] {
                            if nx_c >= cols || ny_c >= rows {
                                continue;
                            }
                            let n_col = self.cell(nx_c, ny_c);
                            for (o, c) in orig.iter().zip(cur.iter()) {
                                if c.hi < o.hi {
                                    for q in n_col {
                                        if q.lo >= c.hi && q.lo < o.hi {
                                            return false;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    true
                });
            if !edges_preserved {
                let unseated = any_breakthrough
                    && any_became_empty
                    && !self.has_parallels_support_fast(s, &all_changed);
                let disconnected =
                    !unseated && self.raised > 0 && !self.has_load_path_fast(&all_changed);
                if unseated || disconnected {
                    for (block, tr) in tile_results.into_iter().enumerate() {
                        if !tr.orig_cols.is_empty() {
                            let tile = Arc::make_mut(&mut self.tiles[block]);
                            for (cell_idx, col) in tr.orig_cols {
                                tile[cell_idx as usize] = col;
                            }
                            self.tile_max_hi[block] = tile
                                .iter()
                                .filter_map(|c| c.last().map(|s| s.hi))
                                .fold(f32::NEG_INFINITY, f32::max);
                        }
                    }
                    self.raised = saved_raised;
                    self.max_lower = saved_max_lower;
                    return 0;
                }
            }
        }

        for dz in per_move {
            self.removed += dz * area;
            volumes_out.push(self.removed);
        }
        count
    }

    fn local_reaches(
        &self,
        sx: usize,
        sy: usize,
        start_span: Span,
        is_goal: &impl Fn(usize, usize, f32) -> bool,
    ) -> bool {
        if is_goal(sx, sy, start_span.lo) {
            return true;
        }
        if [(1, 0), (-1, 0), (0, 1), (0, -1)]
            .into_iter()
            .any(|(dx, dy)| {
                let (mut a, mut b, mut span) = (sx, sy, start_span);
                loop {
                    a = a.wrapping_add_signed(dx);
                    b = b.wrapping_add_signed(dy);
                    let Some(q) = self.cell(a, b).iter().find(|q| span.overlap(**q) > 0.) else {
                        return false;
                    };
                    if is_goal(a, b, q.lo) {
                        return true;
                    }
                    span = *q;
                }
            })
        {
            return true;
        }
        // Bounded 32-node stack local BFS to handle small curved bridges without full-grid scan.
        let mut queue: SmallVec<[(usize, usize, Span); 32]> = SmallVec::new();
        let mut seen: SmallVec<[(usize, usize, usize); 32]> = SmallVec::new();
        let start_k = self
            .cell(sx, sy)
            .iter()
            .position(|q| *q == start_span)
            .unwrap_or(0);
        queue.push((sx, sy, start_span));
        seen.push((sx, sy, start_k));
        let mut head = 0usize;
        while head < queue.len() {
            let (x, y, span) = queue[head];
            head += 1;
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let a = x.wrapping_add_signed(dx);
                let b = y.wrapping_add_signed(dy);
                for (k, q) in self.cell(a, b).iter().enumerate() {
                    if span.overlap(*q) <= 0. {
                        continue;
                    }
                    if is_goal(a, b, q.lo) {
                        return true;
                    }
                    let key = (a, b, k);
                    if seen.len() < 32 && !seen.contains(&key) {
                        seen.push(key);
                        queue.push((a, b, *q));
                    }
                }
            }
        }
        false
    }

    fn has_parallels_support_fast(&self, s: &Setup, coords: &[(usize, usize)]) -> bool {
        use rayon::prelude::*;
        let floor_eps = self.floor + 1e-5;
        let goal = |x: usize, y: usize, lo: f32| crate::audit::seated(self, s, x, y, lo);
        let ok = coords.par_iter().all(|&(cx, cy)| {
            let cur = self.cell(cx, cy);
            if cur.first().is_some_and(|p| p.lo <= floor_eps) {
                return true;
            }
            for (x, y) in [
                (cx, cy),
                (cx.wrapping_sub(1), cy),
                (cx + 1, cy),
                (cx, cy.wrapping_sub(1)),
                (cx, cy + 1),
            ] {
                for &p in self.cell(x, y) {
                    if !self.local_reaches(x, y, p, &goal) {
                        return false;
                    }
                }
            }
            true
        });
        if ok {
            return true;
        }
        crate::audit::support(self, s)["unsupported"] == 0
    }

    fn has_load_path_fast(&self, coords: &[(usize, usize)]) -> bool {
        use rayon::prelude::*;
        let floor_eps = self.floor + 1e-5;
        let goal = |_x: usize, _y: usize, lo: f32| lo <= floor_eps;
        let ok = coords.par_iter().all(|&(cx, cy)| {
            for (x, y) in [
                (cx, cy),
                (cx.wrapping_sub(1), cy),
                (cx + 1, cy),
                (cx, cy.wrapping_sub(1)),
                (cx, cy + 1),
            ] {
                for &p in self.cell(x, y) {
                    if p.lo <= floor_eps {
                        continue;
                    }
                    if !self.local_reaches(x, y, p, &goal) {
                        return false;
                    }
                }
            }
            true
        });
        if ok {
            return true;
        }
        // Fast O(N) contiguous flat-array connectivity check.
        let w = self.cols;
        let h = self.rows;
        let n = w * h;
        let mut base = vec![0u32; n + 1];
        let mut spans = Vec::with_capacity(n + 1024);
        let mut queue = Vec::with_capacity(n);
        for ty in 0..self.ny {
            let y_base = ty * TILE;
            let y_end = (y_base + TILE).min(h);
            for tx in 0..self.nx {
                let x_base = tx * TILE;
                let x_end = (x_base + TILE).min(w);
                let tile = &self.tiles[ty * self.nx + tx];
                for y in y_base..y_end {
                    let tile_row = (y - y_base) * TILE;
                    let grid_row = y * w;
                    for x in x_base..x_end {
                        base[grid_row + x + 1] = tile[tile_row + (x - x_base)].len() as u32;
                    }
                }
            }
        }
        let mut sum = 0u32;
        for b in &mut base[1..] {
            sum += *b;
            *b = sum;
        }
        let total_spans = sum as usize;
        spans.resize(total_spans, Span::new(0., 0.));
        let mut connected = vec![0u8; total_spans];
        for ty in 0..self.ny {
            let y_base = ty * TILE;
            let y_end = (y_base + TILE).min(h);
            for tx in 0..self.nx {
                let x_base = tx * TILE;
                let x_end = (x_base + TILE).min(w);
                let tile = &self.tiles[ty * self.nx + tx];
                for y in y_base..y_end {
                    let tile_row = (y - y_base) * TILE;
                    let grid_row = y * w;
                    for x in x_base..x_end {
                        let i = grid_row + x;
                        let start = base[i] as usize;
                        for (k, &sp) in tile[tile_row + (x - x_base)].iter().enumerate() {
                            let sid = start + k;
                            spans[sid] = sp;
                            if sp.lo <= floor_eps {
                                connected[sid] = 1;
                                queue.push((i as u32, sid as u32));
                            }
                        }
                    }
                }
            }
        }
        let mut head = 0usize;
        while head < queue.len() {
            let (ci, sid) = queue[head];
            head += 1;
            let sp = spans[sid as usize];
            let ci_u = ci as usize;
            let x = ci_u % w;
            let y = ci_u / w;
            let mut visit = |ni: usize| {
                let nb0 = base[ni] as usize;
                let nb1 = base[ni + 1] as usize;
                for nsid in nb0..nb1 {
                    if connected[nsid] == 0 && sp.overlap(spans[nsid]) > 0. {
                        connected[nsid] = 1;
                        queue.push((ni as u32, nsid as u32));
                    }
                }
            };
            if x > 0 {
                visit(ci_u - 1);
            }
            if x + 1 < w {
                visit(ci_u + 1);
            }
            if y > 0 {
                visit(ci_u - w);
            }
            if y + 1 < h {
                visit(ci_u + w);
            }
        }
        connected.iter().all(|&c| c != 0)
    }

    /// A rejected sweep never modifies the stock, including a rejected rapid or holder hit.
    pub fn execute(&mut self, s: &Setup, m: &Motion, to: Point) -> Result<(), String> {
        let parts = bodies(s, m, to);
        mechanical(s, m.from, to, &parts, s.tools[m.tool].length)?;
        for (s, name) in &parts[1..] {
            if self.hits(s, 0.00001) {
                return Err(format!("{name}与余料干涉"));
            }
        }
        let edge = &parts[0].0;
        if m.kind == 0 || m.rpm <= 0. || m.kind > 3 {
            let along = edge.delta.dot(edge.axis);
            let axial = (edge.delta - edge.axis * along).length_squared() < 1e-9
                && (m.from.axis() - to.axis()).length_squared() < 1e-10;
            let mut guard = *edge;
            if !axial {
                let extra = 0.71 * s.pitch + (edge.len + edge.r) * axis_wrap(m.from, to);
                guard.r += extra;
                // Inflate the radial footprint, retaining the actual nose height.
                if let Some(n) = guard.nose.as_mut() {
                    n.flat += extra as f64;
                }
                if guard.ball {
                    guard.start += guard.axis * extra;
                }
                guard.min -= glam::Vec3::splat(extra);
                guard.max += glam::Vec3::splat(extra * 2.);
            }
            if self.hits(&guard, 0.00001) {
                return Err(match m.kind {
                    0 => "快移 G0 撞入余料",
                    6 => "换刀干涉",
                    _ if m.rpm < 0. => "右旋刀具反转切入余料",
                    _ => "主轴未启动或转速为零",
                }
                .into());
            }
        } else {
            let t = &s.tools[m.tool];
            if t.profile == Profile::Drill
                && edge.delta.truncate() != Vec2::ZERO
                && self.hits(edge, 0.)
            {
                return Err("钻头不允许横向切削，请先沿轴向退刀".into());
            }
            let breakthrough = s.parallels && edge.min.z <= self.floor;
            let top = m.from.pos.z.min(to.pos.z) + edge.axis.z * t.flute
                - (1. - edge.axis.z.powi(2)).max(0.).sqrt() * edge.r;
            let tracking = breakthrough
                // Trimming only above every interval bottom cannot break an
                // existing overlap. Cuts reaching a bottom still need a flood.
                || self.raised > 0 && (edge.min.z <= self.max_lower || edge.axis.z != 1.)
                || top <= 0.
                || m.from.a != to.a
                || m.from.c != to.c && to.a != 0.;
            let saved_state = (self.removed, self.raised, self.max_lower);
            let mut undo: SmallVec<[(usize, usize, Column); 16]> = SmallVec::new();
            self.subtract(edge, &mut undo, tracking);
            if (m.from.axis() - to.axis()).length_squared() > 1e-12 {
                // The endpoint envelopes bound the rotating edge at both
                // ends of the microsegment, in addition to its midpoint sweep.
                for p in [m.from, to] {
                    self.subtract(&Sweep::cutter(p, p, t), &mut undo, tracking);
                }
            }
            if tracking && !undo.is_empty() {
                let unseated = breakthrough
                    && undo.iter().any(|&(x, y, _)| self.cell(x, y).is_empty())
                    && crate::audit::support(self, s)["unsupported"] != 0;
                if unseated || (self.raised > 0 && !self.has_load_path_undo(&undo)) {
                    for (x, y, col) in undo {
                        let block = y / TILE * self.nx + x / TILE;
                        let index = y % TILE * TILE + x % TILE;
                        Arc::make_mut(&mut self.tiles[block])[index] = col;
                    }
                    self.removed = saved_state.0;
                    self.raised = saved_state.1;
                    self.max_lower = saved_state.2;
                    return Err("切削将使实体与底部支撑完全分离".into());
                }
            }
        }
        Ok(())
    }
}
impl Stock {
    pub fn fill(
        &mut self,
        f: impl FnMut(usize, usize, &mut Column) -> Result<(), String>,
    ) -> Result<(), String> {
        self.fill_projection(f)?;
        if self.raised > 0 && !self.has_load_path(&[]) {
            return Err("检测到悬空毛坯或分离实体，请修复网格或重新装夹".into());
        }
        Ok(())
    }
    /// Populate ray intervals only. X/Y inspection rays have no physical
    /// base at either end. Actual blanks must go through fill(), above.
    pub(crate) fn fill_projection(
        &mut self,
        mut f: impl FnMut(usize, usize, &mut Column) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut total = 0.;
        self.raised = 0;
        self.max_lower = self.floor;
        self.tile_max_hi.fill(f32::NEG_INFINITY);
        for y in 0..self.rows {
            for x in 0..self.cols {
                let block = y / TILE * self.nx + x / TILE;
                let tile = Arc::make_mut(&mut self.tiles[block]);
                let c = &mut tile[y % TILE * TILE + x % TILE];
                c.clear();
                f(x, y, c)?;
                for s in c.iter() {
                    self.max_lower = self.max_lower.max(s.lo);
                    total += s.length() as f64;
                    self.raised += usize::from(s.lo > self.floor + 1e-5);
                }
                if let Some(last) = c.last() {
                    self.tile_max_hi[block] = self.tile_max_hi[block].max(last.hi);
                }
            }
        }
        self.initial = total * self.step.x as f64 * self.step.y as f64;
        self.removed = 0.;
        if self.initial < 0.00001 {
            return Err("毛坯没有可用的实体区间".into());
        }
        Ok(())
    }
    fn has_load_path_undo(&self, undo: &[(usize, usize, Column)]) -> bool {
        let floor_eps = self.floor + 1e-5;
        let near = |x: usize, y: usize| {
            [
                (x.wrapping_sub(1), y),
                (x + 1, y),
                (x, y.wrapping_sub(1)),
                (x, y + 1),
            ]
        };
        // Fast zero-allocation pass: check if every raised span in the changed
        // columns and their 4-neighbors has a straight-ray load path to the seat.
        let mut any_needs_bfs = false;
        'fast: for &(cx, cy, _) in undo {
            let candidates = [
                (cx, cy),
                (cx.wrapping_sub(1), cy),
                (cx + 1, cy),
                (cx, cy.wrapping_sub(1)),
                (cx, cy + 1),
            ];
            for (x, y) in candidates {
                for p in self.cell(x, y) {
                    if p.lo <= floor_eps {
                        continue;
                    }
                    let connected =
                        [(1, 0), (-1, 0), (0, 1), (0, -1)]
                            .into_iter()
                            .any(|(dx, dy)| {
                                let (mut a, mut b, mut span) = (x, y, *p);
                                loop {
                                    a = a.wrapping_add_signed(dx);
                                    b = b.wrapping_add_signed(dy);
                                    let Some(q) =
                                        self.cell(a, b).iter().find(|q| span.overlap(**q) > 0.)
                                    else {
                                        return false;
                                    };
                                    if q.lo <= floor_eps {
                                        return true;
                                    }
                                    span = *q;
                                }
                            });
                    if !connected {
                        any_needs_bfs = true;
                        break 'fast;
                    }
                }
            }
        }
        if !any_needs_bfs {
            return true;
        }
        let coords: SmallVec<[(usize, usize); 16]> = undo.iter().map(|&(x, y, _)| (x, y)).collect();
        let _ = near;
        self.has_load_path(&coords)
    }
    /// Every new floating component must border a modified column. Starting
    /// there allows local validation without scanning the entire part on each cut.
    fn has_load_path(&self, changed: &[(usize, usize)]) -> bool {
        use std::collections::{HashSet, VecDeque};
        let mut known = HashSet::new();
        let mut pending = VecDeque::new();
        let mut reached = Vec::new();
        let near = |x: usize, y: usize| {
            [
                (x.wrapping_sub(1), y),
                (x + 1, y),
                (x, y.wrapping_sub(1)),
                (x, y + 1),
            ]
        };
        let mut check = |x: usize, y: usize| -> bool {
            for (k, p) in self.cell(x, y).iter().enumerate() {
                if p.lo <= self.floor + 1e-5 || known.contains(&(x, y, k)) {
                    continue;
                }
                // First try to prove connectivity by following a single
                // overlapping run to the seat. A side bore leaves a wide
                // roof. Flooding its entire area for every NC segment is
                // expensive. Failure to find a straight path still requires
                // the general flood below (e.g. winding webs).
                let connected = [(1, 0), (-1, 0), (0, 1), (0, -1)]
                    .into_iter()
                    .any(|(dx, dy)| {
                        let (mut a, mut b, mut span) = (x, y, *p);
                        loop {
                            a = a.wrapping_add_signed(dx);
                            b = b.wrapping_add_signed(dy);
                            let Some(q) = self.cell(a, b).iter().find(|q| span.overlap(**q) > 0.)
                            else {
                                return false;
                            };
                            if q.lo <= self.floor + 1e-5 {
                                return true;
                            }
                            span = *q;
                        }
                    });
                if connected {
                    known.insert((x, y, k));
                    continue;
                }
                pending.clear();
                reached.clear();
                pending.push_back((x, y, k));
                let mut visited = HashSet::new();
                let mut touches = false;
                'component: while let Some(id @ (a, b, i)) = pending.pop_front() {
                    let span = self.cell(a, b)[i];
                    if !visited.insert(id) {
                        continue;
                    }
                    reached.push(id);
                    for (nx, ny) in near(a, b) {
                        for (j, next) in self.cell(nx, ny).iter().enumerate() {
                            if span.overlap(*next) <= 0. {
                                continue;
                            }
                            if next.lo <= self.floor + 1e-5 || known.contains(&(nx, ny, j)) {
                                touches = true;
                                break 'component;
                            }
                            pending.push_back((nx, ny, j));
                        }
                    }
                }
                if !touches {
                    return false;
                }
                known.extend(reached.iter().copied());
            }
            true
        };
        if changed.is_empty() {
            for y in 0..self.rows {
                for x in 0..self.cols {
                    if !check(x, y) {
                        return false;
                    }
                }
            }
        } else {
            for &(x, y) in changed {
                if !check(x, y) {
                    return false;
                }
                for (u, v) in near(x, y) {
                    if !check(u, v) {
                        return false;
                    }
                }
            }
        }
        true
    }
    pub fn encode(&self) -> String {
        use base64::Engine;
        let mut bytes = vec![];
        for y in 0..self.rows {
            for x in 0..self.cols {
                let c = self.cell(x, y);
                bytes.push(c.len() as u8);
                for s in c {
                    bytes.extend_from_slice(&s.lo.to_le_bytes());
                    bytes.extend_from_slice(&s.hi.to_le_bytes());
                }
            }
        }
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }
    pub fn decode(s: &Setup, text: &str) -> Result<Self, String> {
        use base64::Engine;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(text)
            .map_err(|_| "毛坯数据损坏")?;
        let mut grid = Self::new(s);
        let mut idx = 0;
        grid.fill(|_, _, c| {
            let n = *bytes.get(idx).ok_or("毛坯缺少区间")? as usize;
            idx += 1;
            if n > 32 {
                return Err("毛坯分层过多".into());
            }
            let mut last = -s.height;
            for _ in 0..n {
                let raw = bytes.get(idx..idx + 8).ok_or("毛坯区间截断")?;
                idx += 8;
                let lo = f32::from_le_bytes(raw[..4].try_into().unwrap());
                let hi = f32::from_le_bytes(raw[4..].try_into().unwrap());
                if !(lo >= last && lo < hi && hi <= 0.) {
                    return Err("毛坯区间无效".into());
                }
                c.push(Span::new(lo, hi));
                last = hi;
            }
            Ok(())
        })?;
        if idx != bytes.len() {
            return Err("毛坯网格尺寸不符".into());
        }
        Ok(grid)
    }
}
