use crate::{program::*, stock::Stock};
use serde::Serialize;

#[derive(Clone, Serialize, Debug)]
pub struct Alarm {
    pub line: usize,
    pub reason: String,
    pub time: f64,
    pub xyz: [f32; 3],
}
#[derive(Clone)]
struct Checkpoint {
    next: usize,
    stock: Stock,
}
#[derive(Clone)]
pub struct State {
    pub changer: Option<crate::atc::Exchange>,
    pub point: Point,
    pub time: f64,
    pub movement: Motion,
    pub speed: f32,
    pub turns: f64,
    pub mrr: f64,
    pub alarm: Option<Alarm>,
}
impl State {
    pub fn spindle_tool(&self) -> Option<usize> {
        self.changer.map_or(Some(self.movement.tool), |c| c.spindle)
    }
}
pub struct Simulation {
    pub setup: Setup,
    pub program: Program,
    pub stock: Stock,
    checkpoints: Vec<Checkpoint>,
    pub(crate) next: usize,
    interval: usize,
    base: Option<Stock>,
    pub(crate) volumes: Vec<f64>,
    pub blocked: Option<Alarm>,
    pub custom: bool,
    cached: Option<State>,
}
impl Simulation {
    pub fn new(setup: Setup, code: &str) -> Result<Self, String> {
        Self::with_stock(setup, code, None)
    }
    pub fn blank(&self) -> &Stock {
        &self.checkpoints[0].stock
    }
    pub(crate) fn current_point(&self) -> Point {
        self.cached
            .as_ref()
            .map_or(self.program.moves[0].from, |s| s.point)
    }
    pub fn with_stock(setup: Setup, code: &str, blank: Option<Stock>) -> Result<Self, String> {
        let program = Program::parse(code, &setup)?;
        Self::from_program(setup, program, blank)
    }
    pub(crate) fn refined(setup: Setup, code: &str, blank: Option<Stock>) -> Result<Self, String> {
        let program = Program::refined(code, &setup)?;
        Self::from_program(setup, program, blank)
    }
    pub(crate) fn segmented(setup: Setup, code: &str) -> Result<Self, String> {
        let program = Program::segmented(code, &setup)?;
        Self::from_program(setup, program, None)
    }
    pub(crate) fn replay_fine(
        &self,
        setup: Setup,
        code: &str,
        blank: Option<Stock>,
    ) -> Result<Self, String> {
        if self.program.moves.segmented() {
            if blank.is_some() {
                return Err("分段复算需要原始规则毛坯".into());
            }
            Self::segmented(setup, code)
        } else {
            Self::refined(setup, code, blank)
        }
    }
    pub(crate) fn execution(&self) -> serde_json::Value {
        let moves = &self.program.moves;
        if !moves.segmented() {
            return serde_json::Value::Null;
        }
        serde_json::json!({"page_size":moves.span(),"pages":moves.pages(),"moves":moves.len(),"executed":self.next,
        "complete":self.next==moves.len() && self.blocked.is_none() && self.program.ended,
        "removed":self.stock.removed,"volume_samples":self.volumes.len()})
    }
    pub(crate) fn advance_page(&mut self) -> Result<serde_json::Value, String> {
        let moves = &self.program.moves;
        if !moves.segmented()
            || self.next == moves.len()
            || self.blocked.is_some()
            || self.base.is_some()
        {
            return Err("需要位于完整运动边界且未结束的分段任务".into());
        }
        let start = self.next;
        let end = start + moves.chunk(start, moves.len()).len();
        let time = moves[end - 1].end;
        let initial = self.stock.removed;
        let state = self.seek_inner(time, Some(end));
        Ok(
            serde_json::json!({"start":start,"end":self.next,"target":end,"initial_removed":initial,
            "removed":self.stock.removed,"alarm":state.alarm,"time":state.time,"execution":self.execution()}),
        )
    }
    pub(crate) fn disable_checkpoints(&mut self) {
        self.interval = usize::MAX;
    }
    fn from_program(setup: Setup, program: Program, blank: Option<Stock>) -> Result<Self, String> {
        let custom = blank.is_some();
        if custom && program.moves.iter().any(|m| m.kind == FLIP_X) {
            return Err("自动翻面只支持规则对称毛坯".into());
        }
        let stock = blank.unwrap_or_else(|| Stock::new(&setup));
        let capacity = (6_000_000 / (stock.cols * stock.rows)).clamp(3, 36);
        let interval = program.moves.len().div_ceil(capacity).max(1);
        let checkpoints = vec![Checkpoint {
            next: 0,
            stock: stock.clone(),
        }];
        Ok(Self {
            setup,
            program,
            stock,
            checkpoints,
            next: 0,
            interval,
            base: None,
            volumes: vec![0.],
            blocked: None,
            custom,
            cached: None,
        })
    }
    fn reset_partial(&mut self) {
        if let Some(s) = self.base.take() {
            self.stock = s;
        }
    }
    pub fn seek(&mut self, requested: f64) -> State {
        self.seek_inner(requested, None)
    }
    fn seek_inner(&mut self, requested: f64, stop: Option<usize>) -> State {
        let mut time = requested.clamp(0., self.program.total);
        if let Some(alarm) = &self.blocked {
            time = time.min(alarm.time)
        }
        // Orbiting or toggling layers at a fixed time must not invalidate stock tiles.
        if let Some(previous) = &self.cached {
            if previous.time == time && stop.is_none() {
                return previous.clone();
            }
        }
        self.reset_partial();
        let target = stop.unwrap_or_else(|| self.program.moves.partition_point(|m| m.end <= time));
        let checkpoint = self
            .checkpoints
            .iter()
            .rev()
            .find(|c| c.next <= target)
            .unwrap();
        if target < self.next || self.next < checkpoint.next {
            self.next = checkpoint.next;
            self.stock = checkpoint.stock.clone();
        }
        let mut m = self.program.moves[self.next.min(self.program.moves.len() - 1)];
        let mut point = m.from;
        let mut speed = 0.;
        let mut batch_cooldown = 0usize;
        let mut batch_cap = 1024usize;
        while self.next < stop.unwrap_or(self.program.moves.len()) {
            // Parallel tile-binned batch execution for long full-move spans!
            if batch_cooldown == 0 && self.next + 32 <= target {
                let next_cp = ((self.next / self.interval) + 1) * self.interval;
                let batch_end = target.min(next_cp);
                if batch_end >= self.next + 32 {
                    let mut batch_vols = Vec::new();
                    let committed = self.stock.execute_batch(
                        &self.setup,
                        self.program.moves.chunk(self.next, batch_end),
                        batch_cap,
                        &mut batch_vols,
                    );
                    if committed > 0 {
                        let prev_next = self.next;
                        self.next += committed;
                        if self.volumes.len() < self.next + 1 {
                            let skip = self.volumes.len().saturating_sub(prev_next + 1);
                            self.volumes.extend_from_slice(&batch_vols[skip..]);
                        }
                        if self.next.is_multiple_of(self.interval)
                            && self.checkpoints.last().unwrap().next < self.next
                        {
                            self.checkpoints.push(Checkpoint {
                                next: self.next,
                                stock: self.stock.clone(),
                            });
                        }
                        if committed >= batch_cap {
                            batch_cap = (batch_cap * 2).min(8192);
                        } else if committed < batch_cap / 2 {
                            batch_cap = (committed * 2).clamp(128, 4096);
                        }
                        m = self.program.moves[self.next - 1];
                        point = m.to;
                        speed = 0.;
                        continue;
                    } else {
                        // Avoid retrying the same failing/rollback region every move.
                        batch_cooldown = 16;
                        batch_cap = (batch_cap / 2).max(128);
                    }
                }
            }
            batch_cooldown = batch_cooldown.saturating_sub(1);
            m = self.program.moves[self.next];
            let full = m.end <= time;
            let (to, v) = m.sample(time, self.setup.accel);
            point = if full { m.to } else { to };
            speed = v;
            if !full {
                self.base = Some(self.stock.clone())
            }
            let future = self.program.moves.lookahead(self.next + 1);
            let next = &*future;
            let attempt = self
                .stock
                .execute_feed(&self.setup, &m, point, next)
                .and_then(|()| {
                    if full && m.kind == FLIP_X {
                        self.stock.flip_x(&self.setup)?
                    }
                    Ok(())
                });
            if let Err(mut reason) = attempt {
                // Find a non-intersecting prefix, then commit it once. No motion past this time.
                if self.base.is_none() {
                    self.base = Some(self.stock.clone())
                }
                let mut lo = m.start;
                let mut hi = time.min(m.end);
                for _ in 0..22 {
                    let mid = 0.5 * (lo + hi);
                    let p = m.sample(mid, self.setup.accel).0;
                    match self.stock.clone().execute_feed(&self.setup, &m, p, next) {
                        Ok(()) => lo = mid,
                        Err(s) => {
                            hi = mid;
                            reason = s
                        }
                    }
                }
                time = lo;
                point = m.sample(lo, self.setup.accel).0;
                let _ = self.stock.execute_feed(&self.setup, &m, point, next);
                self.blocked = Some(Alarm {
                    line: m.line,
                    reason,
                    time,
                    xyz: point.pos.to_array(),
                });
                break;
            }
            if !full {
                break;
            }
            self.next += 1;
            if self.volumes.len() == self.next {
                self.volumes.push(self.stock.removed)
            }
            if self.next.is_multiple_of(self.interval)
                && self.checkpoints.last().unwrap().next < self.next
            {
                self.checkpoints.push(Checkpoint {
                    next: self.next,
                    stock: self.stock.clone(),
                })
            }
        }
        if self.next == self.program.moves.len() {
            point = m.to;
        }
        let alarm = self
            .blocked
            .as_ref()
            .filter(|a| time + 1e-8 >= a.time)
            .cloned();
        let (instant_rpm, turns) = m.spindle(time);
        m.rpm = instant_rpm;
        let stopped = alarm.is_some() || time >= self.program.total;
        if stopped {
            speed = 0.;
            if self.program.ended || alarm.is_some() {
                m.rpm = 0.;
                m.coolant = false;
            }
        }
        let mut mrr = 0.;
        if !stopped && m.kind != 0 && m.kind <= 3 && m.rpm > 0. {
            let index = self
                .program
                .moves
                .partition_point(|a| a.end < time - 0.2)
                .min(self.next);
            let dt = time - self.program.moves[index].start;
            if dt > 0.0001 {
                mrr = 60. * (self.stock.removed - self.volumes[index]).max(0.) / dt / 1000.;
            }
        }
        let changer = if m.kind == crate::atc::EXCHANGE {
            self.program.exchange(time)
        } else {
            None
        };
        if let Some(c) = changer {
            if !stopped {
                speed = c.feed;
            }
            if let Some(loaded) = c.spindle {
                m.tool = loaded;
                point.pos.z = c.gauge_z
                    - self.setup.height
                    - self.setup.lift()
                    - self.setup.tools[loaded].length;
            } else {
                // No TCP exists. Report the mounting plane and a vacant spindle.
                point.pos.z = c.gauge_z - self.setup.height - self.setup.lift();
            }
        }
        let result = State {
            changer,
            point,
            time,
            movement: m,
            speed,
            turns: changer.map_or(turns, |c| c.turns),
            mrr,
            alarm,
        };
        self.cached = Some(result.clone());
        result
    }
}

#[cfg(test)]
mod segmented_tests {
    use super::*;
    fn split(setup: Setup, code: &str, page: usize) -> Simulation {
        let program = Program::parse_bound(code, &setup, MAX_PROGRAM_MOVES, Some(page)).unwrap();
        Simulation::from_program(setup, program, None).unwrap()
    }
    #[test]
    fn continuity_through_cut_modal_arcs_spindle_and_atc() {
        let s = Setup::default();
        let code="G90 G21 G17\nG0 Z6\nM3 S8000\nM8\nG1 Z-1 F70\nX10 F120\nG3 X0 Y10 I-10 J0\nG91 G1 X-8\nG90 G0 Z25\nM9\nM5\nT2 M6\nM3 S6000\nG0 X20 Y0\nG1 Z-1 F50\nG0 Z25\nM5\nM30\n";
        let mut full = Simulation::new(s.clone(), code).unwrap();
        assert!(full.seek(f64::MAX).alarm.is_none());
        for page in [1, 3, 17, 64] {
            let mut run = split(s.clone(), code, page);
            assert_eq!(run.program.total, full.program.total);
            assert_eq!(run.program.moves.len(), full.program.moves.len());
            let mut next = 0;
            let mut volume = 0.;
            while next < run.program.moves.len() {
                let v = run.advance_page().unwrap();
                assert!(v["alarm"].is_null(), "{v}");
                assert_eq!(v["start"], next);
                assert_eq!(v["initial_removed"].as_f64(), Some(volume));
                assert_eq!(run.next, (next + page).min(run.program.moves.len()));
                next = run.next;
                volume = run.stock.removed;
            }
            assert_eq!(run.stock.encode(), full.stock.encode());
            assert_eq!(run.volumes, full.volumes);
            assert_eq!(run.cutting_summary(), full.cutting_summary());
            assert_eq!(
                serde_json::to_value(&run.program.changes).unwrap(),
                serde_json::to_value(&full.program.changes).unwrap()
            );
            run.seek(0.);
            run.seek(f64::MAX);
            assert_eq!(run.stock.encode(), full.stock.encode());
        }
    }
    #[test]
    fn flip_once_between_pages_preserves_stock_and_history() {
        let s = Setup {
            bonded: true,
            jaw: 0.,
            parallels: false,
            ..Setup::default()
        };
        let code = "M3 S8000\nG0 Y8\nG1 Z-1 F70\nG0 Z25\nM5\nAXIS_FLIP_X\nG0 X6\nM30\n";
        let mut full = Simulation::new(s.clone(), code).unwrap();
        assert!(full.seek(f64::MAX).alarm.is_none());
        let mut run = split(s, code, 1);
        while run.next < run.program.moves.len() {
            assert!(run.advance_page().unwrap()["alarm"].is_null());
        }
        assert!(run.stock.removed > 0.);
        assert_eq!(run.stock.encode(), full.stock.encode());
        assert_eq!(run.volumes, full.volumes);
    }
    #[test]
    fn later_page_alarm_stops_at_global_line() {
        let mut s = split(Setup::default(), "G0 Z10\nG0 X8\nG0 Z-4\nG0 X10\nM30", 2);
        assert!(s.advance_page().unwrap()["alarm"].is_null());
        while s.blocked.is_none() {
            s.advance_page().unwrap();
        }
        assert_eq!(s.blocked.as_ref().unwrap().line, 3);
        assert!(s.advance_page().is_err());
        assert_eq!(s.stock.removed, 0.);
    }
    #[test]
    fn over_desktop_limit_without_one_large_vector() {
        let code = format!("G90\n{}M30\n", "G0 Z5\nG0 Z55\n".repeat(140001));
        let s = Setup::default();
        assert!(Program::parse(&code, &s).is_err());
        let p = Program::segmented(&code, &s).unwrap();
        assert!(p.moves.len() > MAX_PROGRAM_MOVES);
        assert!(p.moves.pages() > 40);
        assert!(p.moves.chunk(0, p.moves.len()).len() <= 32768);
    }
}
