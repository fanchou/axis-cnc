//! Side-loading, fixed-pocket tool changer. Coordinates relative to the C platter.
pub const STATION_X: f32 = -112.;
pub const SEAT_Z: f32 = 218.;
pub const EXCHANGE: u8 = 6;
pub const DEFAULT_POCKETS: usize = 8;
pub const POCKETS: usize = 16;
pub const RADIUS: f32 = 84.;
pub const PARK_X: f32 = -316.;
pub const LIFT: f32 = crate::machine::GAUGE_LIMIT - SEAT_Z;
pub const STEP: f32 = std::f32::consts::TAU / DEFAULT_POCKETS as f32;
pub fn radius(pockets: usize) -> f32 {
    if pockets > DEFAULT_POCKETS {
        104.
    } else {
        RADIUS
    }
}
pub fn step(pockets: usize) -> f32 {
    std::f32::consts::TAU / pockets.max(1) as f32
}
use crate::program::{Motion, Program, Setup};
use serde::Serialize;

/// One event per actual exchange. Tool indices and pocket indices are distinct.
#[derive(Debug, Clone, Serialize)]
pub struct Cycle {
    pub line: usize,
    pub old: usize,
    pub new: usize,
    pub from: usize,
    pub to: usize,
    #[serde(skip)]
    pub pockets: usize,
    pub start: f64,
    pub end: f64,
    pub edges: [f64; 9],
    #[serde(skip)]
    pub first: usize,
    #[serde(skip)]
    pub dock: usize,
    #[serde(skip)]
    pub last: usize,
}
#[derive(Debug, Clone, Copy)]
pub struct Exchange {
    pub spindle: Option<usize>,
    pub slide: f32,
    pub angle: f32,
    pub gauge_z: f32,
    pub feed: f32,
    pub turns: f64,
}
impl Cycle {
    pub fn new(
        line: usize,
        pockets: usize,
        slots: &[usize],
        old: usize,
        new: usize,
        first: usize,
        dock: usize,
    ) -> Self {
        let slot = |t| slots.iter().position(|&v| v == t).unwrap();
        Self {
            line,
            old,
            new,
            from: slot(old),
            to: slot(new),
            pockets,
            first,
            dock,
            last: dock,
            start: 0.,
            end: 0.,
            edges: [0.; 9],
        }
    }
    fn steps(&self) -> i32 {
        let n = self.pockets.max(1) as i32;
        (self.from as i32 - self.to as i32 + n / 2).rem_euclid(n) - n / 2
    }
    /// Minimum-jerk Z travel has peak speed 1.875*d/t and acceleration
    /// 10/sqrt(3)*d/t². A short user setting must not bypass these limits.
    pub fn duration(&mut self, s: &Setup) -> f32 {
        let lift = (5.774 * LIFT / s.accel)
            .sqrt()
            .max(1.875 * LIFT * 60. / s.rapid)
            .max(0.34);
        let index = 0.48 + 0.22 * (self.steps().abs() - 1) as f32;
        let orient = (5.774 * 30. / s.drive.rpm_per_second).sqrt().max(0.24);
        let phases = [orient, 0.52, 0.16, lift, index, lift, 0.16, 0.52];
        let sum: f32 = phases.iter().sum();
        let duration = s.drive.change_seconds.max(sum);
        for (i, t) in phases.into_iter().enumerate() {
            self.edges[i + 1] = self.edges[i] + (duration * t / sum) as f64;
        }
        duration
    }
    pub fn schedule<T: std::ops::Index<usize, Output = Motion> + ?Sized>(&mut self, moves: &T) {
        let m = &moves[self.dock];
        self.start = moves[self.first].start;
        self.end = moves[self.last].end;
        for t in &mut self.edges {
            *t += m.start;
        }
        self.edges[8] = m.end;
    }
    fn exchange(&self, t: f64, turns: f64) -> Exchange {
        // Position is a pure function of NC time. Seeking never mutates pockets.
        let f = |i: usize| {
            let u = ((t - self.edges[i]) / (self.edges[i + 1] - self.edges[i])).clamp(0., 1.);
            u * u * u * (10. + u * (-15. + 6. * u))
        };
        let velocity = |i: usize| {
            let dt = self.edges[i + 1] - self.edges[i];
            let u = ((t - self.edges[i]) / dt).clamp(0., 1.);
            30. * u * u * (1. - u) * (1. - u) / dt
        };
        let spindle = if t < self.edges[3] {
            Some(self.old)
        } else if t < self.edges[7] {
            None
        } else {
            Some(self.new)
        };
        let angular = step(self.pockets);
        Exchange {
            spindle,
            slide: (f(1) - f(7)) as f32,
            angle: angular * (self.steps() as f32 * f(4) as f32 - self.from as f32),
            gauge_z: SEAT_Z + LIFT * (f(3) - f(5)) as f32,
            feed: LIFT * 60. * (velocity(3) + velocity(5)) as f32,
            turns: turns + (turns.round() - turns) * f(0),
        }
    }
}
impl Program {
    pub fn cycle(&self, t: f64) -> Option<&Cycle> {
        let i = self.changes.partition_point(|v| v.end <= t);
        self.changes.get(i).filter(|c| c.start <= t)
    }
    pub fn exchange(&self, t: f64) -> Option<Exchange> {
        let i = self.changes.partition_point(|v| v.edges[0] <= t);
        let c = self.changes.get(i.checked_sub(1)?)?;
        (t <= c.edges[8]).then(|| c.exchange(t, self.moves[c.dock].turns))
    }
}
