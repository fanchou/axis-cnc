//! Check connectivity after a cutter step. A disconnected chip can be
//! classified only when the immediate continuation certifies its removal.
use super::*;

type Node = (usize, usize, usize);

fn neighbors(x: usize, y: usize) -> [(usize, usize); 4] {
    [
        (x.wrapping_sub(1), y),
        (x + 1, y),
        (x, y.wrapping_sub(1)),
        (x, y + 1),
    ]
}

// Epoch stamps distinguish the current search from previously proven paths.
// Reuse the two most common interval layers without hashing on each visit.
// Higher interval counts (undercuts) use an unbounded sparse fallback.
#[derive(Default)]
struct Visits {
    plane: Vec<[u32; 2]>,
    extra: std::collections::HashMap<Node, u32>,
    stride: usize,
    begin: u32,
    search: u32,
}

impl Visits {
    fn reset(&mut self, cols: usize, rows: usize) {
        let area = cols * rows;
        if self.plane.len() < area {
            self.plane.resize(area, [0; 2]);
        }
        if self.search > u32::MAX / 2 {
            self.plane.fill([0; 2]);
            self.search = 0;
        }
        self.extra.clear();
        self.stride = cols;
        self.begin = self.search;
    }

    #[inline]
    fn mark(&mut self, id: Node) -> u32 {
        let (x, y, k) = id;
        let slot = if k < 2 {
            &mut self.plane[y * self.stride + x][k]
        } else {
            self.extra.entry(id).or_default()
        };
        if *slot > self.begin {
            return *slot;
        }
        *slot = self.search;
        0
    }
}

thread_local! {
    static PATHS: std::cell::RefCell<Visits> = std::cell::RefCell::default();
}

impl Stock {
    // All new components touch a changed column or one of its neighbours.
    // Cache spans with a witnessed route to the base for the current sweep.
    // Search towards the centre first, but always follow actual overlaps.
    pub(super) fn supported_cut(
        &mut self,
        undo: &[(usize, usize, Column)],
        m: &Motion,
        tool: &Tool,
        next: &[Motion],
    ) -> bool {
        PATHS.with_borrow_mut(|v| self.trace_paths(undo, m, tool, next, v))
    }

    fn trace_paths(
        &mut self,
        undo: &[(usize, usize, Column)],
        m: &Motion,
        tool: &Tool,
        next: &[Motion],
        known: &mut Visits,
    ) -> bool {
        known.reset(self.cols, self.rows);
        let floor = self.floor + 1e-5;
        let mut stack = Vec::new();
        let mut component = Vec::new();
        let mut chips = Vec::new();
        for &(cx, cy, _) in undo {
            for (sx, sy) in std::iter::once((cx, cy)).chain(neighbors(cx, cy)) {
                for (si, start) in self.cell(sx, sy).iter().enumerate() {
                    let seed = (sx, sy, si);
                    if start.lo <= floor {
                        continue;
                    }
                    known.search += 1;
                    if known.mark(seed) != 0 {
                        continue;
                    }
                    component.clear();
                    stack.clear();
                    stack.push(seed);
                    component.push(seed);
                    let mut seated = false;
                    'search: while let Some((x, y, k)) = stack.pop() {
                        let span = self.cell(x, y)[k];
                        let mut around = neighbors(x, y);
                        if x * 2 < self.cols {
                            around.swap(0, 1);
                        }
                        if y * 2 < self.rows {
                            around.swap(2, 3);
                        }
                        if (x * 2).abs_diff(self.cols) > (y * 2).abs_diff(self.rows) {
                            around.rotate_left(2);
                        }
                        for (a, b) in around {
                            for (j, p) in self.cell(a, b).iter().enumerate() {
                                if span.overlap(*p) <= 0. {
                                    continue;
                                }
                                let id = (a, b, j);
                                if p.lo <= floor {
                                    seated = true;
                                    break 'search;
                                }
                                let seen = known.mark(id);
                                if seen == 0 {
                                    stack.push(id);
                                    component.push(id);
                                } else if seen != known.search {
                                    seated = true;
                                    break 'search;
                                }
                            }
                        }
                    }
                    if !seated {
                        if !self.certified_chip(&component, m, tool, next) {
                            return false;
                        }
                        chips.extend_from_slice(&component);
                    }
                }
            }
        }
        // Commit only after every component was checked. Rollback never
        // needs to restore neighbours outside the original undo buffer.
        chips.sort_unstable();
        for (x, y, k) in chips.into_iter().rev() {
            let block = y / TILE * self.nx + x / TILE;
            let col = &mut Arc::make_mut(&mut self.tiles[block])[y % TILE * TILE + x % TILE];
            let chip = col.remove(k);
            self.raised -= 1;
            self.removed += chip.length() as f64 * self.step.x as f64 * self.step.y as f64;
        }
        true
    }

    fn certified_chip(&self, component: &[Node], m: &Motion, tool: &Tool, next: &[Motion]) -> bool {
        let step = self.step.min_element();
        let length: f64 = component
            .iter()
            .map(|&(x, y, k)| self.cell(x, y)[k].length() as f64)
            .sum();
        if length >= step as f64 || m.kind != 1 || m.rpm <= 0. || !tool.ball {
            return false;
        }
        // One sub-cell of material at most. The same tool must cover every
        // interval in a continuous local feed, without crossing a rapid,
        // stop, change of tool or change of direction.
        let forward = m.to.pos - m.from.pos;
        let mut sweeps = Vec::new();
        for p in std::iter::once(m).chain(next.iter().take(8)) {
            if p.kind != 1
                || p.tool != m.tool
                || p.rpm <= 0.
                || p.feed != m.feed
                || (p.to.pos - p.from.pos).dot(forward) <= 0.
                || p.to.pos.distance(m.from.pos) > tool.diameter * 0.25
            {
                break;
            }
            sweeps.push(Sweep::cutter(p.from, p.to, tool).prepare());
        }
        component.iter().all(|&(x, y, k)| {
            let at = self.center(x, y);
            let span = self.cell(x, y)[k];
            sweeps.iter().any(|sw| {
                sw.intersect(at)
                    .is_some_and(|cut| cut.lo <= span.lo && cut.hi >= span.hi)
            })
        })
    }
}
