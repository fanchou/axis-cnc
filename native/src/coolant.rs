//! Visual approximation of the two spindle nozzles, in mm and seconds.
//! Trace each ballistic centreline to the first obstruction in the CURRENT
//! tool/fixture/stock state. This module never changes the cutting simulation.
use crate::mesh::{Mesh, WATER};
use crate::program::{Point, Setup, Tool};
use crate::stock::Stock;
use glam::{vec3, Mat4, Vec3};
use std::f32::consts::TAU;

const SPEED: f32 = 4400.;
const GRAVITY: f32 = 9806.65;
struct Jet {
    source: Vec3,
    delta: Vec3,
    sag: f32,
}
impl Jet {
    fn new(t: &Tool, side: f32) -> Self {
        let source = crate::machine::outlet(side) + Vec3::Z * t.length;
        let target = vec3(side * 0.88, -0.475, 0.) * (t.diameter * 0.5 + 1.6);
        let delta = target - source;
        let seconds = delta.length() / SPEED;
        Self {
            source,
            delta,
            sag: 0.5 * GRAVITY * seconds * seconds,
        }
    }
    fn at(&self, u: f32) -> Vec3 {
        self.source + self.delta * u + Vec3::Z * (self.sag * u * (1. - u))
    }
}
struct Trace<'a> {
    stock: &'a Stock,
    tool: &'a Tool,
    fixed: Vec<(Vec3, Vec3)>,
    local: Mat4,
    base: f32,
}
impl Trace<'_> {
    fn contact(&self, p: Vec3) -> bool {
        if p.z >= 0. {
            let radius = if p.z >= self.tool.length {
                self.tool.holder * 0.5
            } else {
                self.tool.radius_at(p.z)
            };
            if p.truncate().length_squared() <= radius * radius {
                return true;
            }
        }
        let q = self.local.transform_point3(p);
        if q.z <= self.base {
            return true;
        }
        if q.z > 0. {
            return false;
        }
        if self
            .fixed
            .iter()
            .any(|&(centre, size)| (q - centre).abs().cmple(size * 0.5).all())
        {
            return true;
        }
        let xy = ((q.truncate() - self.stock.origin) / self.stock.step).floor();
        if xy.min_element() < 0. {
            return false;
        }
        self.stock
            .cell(xy.x as usize, xy.y as usize)
            .iter()
            .any(|span| q.z >= span.lo && q.z <= span.hi)
    }
    fn impact(&self, jet: &Jet) -> (f32, bool) {
        let du = 0.18 / jet.delta.length();
        let mut u = 0.;
        while u * jet.delta.length() < 220. {
            if self.contact(jet.at(u)) {
                let mut a = (u - du).max(0.);
                let mut b = u;
                for _ in 0..7 {
                    let m = (a + b) * 0.5;
                    if self.contact(jet.at(m)) {
                        b = m;
                    } else {
                        a = m;
                    }
                }
                return (a, true);
            }
            u += du;
        }
        (u, false)
    }
}
pub fn spray(setup: &Setup, stock: &Stock, t: &Tool, point: Point, time: f32) -> Mesh {
    let mut fixed = setup.jaws();
    fixed.extend(setup.jaws().iter().map(Setup::shoe));
    fixed.extend(setup.rails());
    let trace = Trace {
        stock,
        tool: t,
        fixed,
        local: Mat4::from_translation(point.pos)
            * Mat4::from_rotation_z(-point.c.to_radians())
            * Mat4::from_rotation_x(-point.a.to_radians()),
        base: -setup.height - if setup.bonded { 0. } else { setup.lift() },
    };
    let mut m = Mesh::default();
    for side in [-1., 1.] {
        let jet = Jet::new(t, side);
        let (stop, hit) = trace.impact(&jet);
        if stop < 0.001 {
            continue;
        }
        let across = jet.delta.cross(Vec3::X).normalize();
        let other = jet.delta.normalize().cross(across);
        m.patch(9, 36, WATER, |i, j| {
            let u = j as f32 / 36.;
            let a = i as f32 * TAU / 9.;
            let phase = u * 41. - time * 87.;
            let width = (0.87 + u * 0.26) * (1. + u * 0.17 * (phase + a * 3.).sin());
            (
                jet.at(stop * u) + width * (across * a.sin() + other * a.cos()),
                u,
            )
        });
        if !hit {
            continue;
        }
        // Short-lived secondary drops disperse at impact. Stop drawing a drop
        // as soon as its trajectory re-enters the stock or the cutter.
        let root = jet.at((stop - 1.0 / jet.delta.length()).max(0.));
        for i in 0..42 {
            let k = i as f32 + side * 37.;
            let phase = (time * 15. + k * 0.618).rem_euclid(1.);
            let a = k * 2.39996;
            let v = vec3(a.cos(), a.sin(), 0.75 + 0.45 * (k * 0.73).cos())
                * (156. + 92. * (a * 4.4).sin());
            let drop = |u: f32| {
                let t = u * 0.052;
                root + v * t - Vec3::Z * (0.5 * GRAVITY * t * t)
            };
            if (1..=7).any(|j| trace.contact(drop(phase * j as f32 / 7.))) {
                continue;
            }
            let p = drop(phase);
            let q = drop((phase - 0.072).max(0.));
            let d = 0.13 + 0.16 * (1. - phase);
            m.at(
                Mat4::from_translation(p)
                    * Mat4::from_quat(glam::Quat::from_rotation_arc(
                        Vec3::Z,
                        (p - q).try_normalize().unwrap_or(Vec3::Z),
                    )),
                |m| m.block(Vec3::ZERO, vec3(d, d, (p - q).length() + d), WATER),
            );
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn streams_stop_on_the_unmachined_face_in_part_space() {
        let s = Setup::default();
        let stock = Stock::new(&s);
        for tilt in [0., 31.] {
            let p = Point {
                pos: vec3(0., 0., -3.),
                a: tilt,
                c: 35.,
            };
            let m = spray(&s, &stock, &s.tools[0], p, 0.1);
            assert!(!m.vertices.is_empty());
            let local =
                Mat4::from_rotation_z(-p.c.to_radians()) * Mat4::from_rotation_x(-p.a.to_radians());
            let trace = Trace {
                stock: &stock,
                tool: &s.tools[0],
                fixed: vec![],
                base: -s.height,
                local: Mat4::from_translation(p.pos) * local,
            };
            for side in [-1., 1.] {
                let jet = Jet::new(&s.tools[0], side);
                let (u, hit) = trace.impact(&jet);
                assert!(hit);
                assert!(!trace.contact(jet.at(u)));
                assert!(trace.contact(jet.at(u + 0.0001)));
            }
        }
    }
}
