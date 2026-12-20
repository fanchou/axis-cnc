//! A/C observation uses program time. Neither the NC nor the sweep is retimed.
use crate::program::{Motion, Point, Program, Setup};
use glam::{DMat3, DVec3};
use serde_json::{json, Value};

pub(crate) fn timeline(p: &Program, source: &str) -> Value {
    // start/end, source lines, bit mask (A=1 C=2), feed flag, signed travel.
    type Run = (f64, f64, usize, usize, u8, u8, f64, f64);
    let mut runs: Vec<Run> = Vec::new();
    // Keep signed deltas for existing projects. A full rocking cycle can
    // have zero net tilt, so also expose extrema and total C travel.
    let mut ranges: Vec<[f64; 3]> = Vec::new();
    let mut seconds = [0.; 4];
    let mut joint = 0;
    let mut phases = Vec::new();
    let mut markers = source
        .lines()
        .enumerate()
        .filter_map(|(i, line)| {
            let text = line.trim_start();
            if !text.starts_with('(') {
                return None;
            }
            let tag = text.to_ascii_uppercase();
            let kind = if tag.contains("FINISH")
                || tag.contains("CHAMFER")
                || tag.contains("KEYWAY CORNERS")
                || tag.contains("精修")
                || tag.contains("精加工")
            {
                "finish"
            } else if tag.contains("REST ") || tag.contains("清根") {
                "rest"
            } else if tag.contains("ROUGH")
                || tag.starts_with("(OP A D")
                || tag.starts_with("(OP B D")
                || tag.contains("粗加工")
            {
                "rough"
            } else {
                return None;
            };
            Some((i + 1, kind))
        })
        .peekable();
    let mut active = false;
    for m in &p.moves {
        while markers.peek().is_some_and(|v| v.0 <= m.line) {
            let (_, kind) = markers.next().unwrap();
            if phases
                .last()
                .is_none_or(|v: &(f64, &str, usize)| v.1 != kind)
            {
                phases.push((m.start, kind, m.line));
            }
        }
        if m.kind == crate::program::FLIP_X {
            phases.push((m.start, "flip", m.line));
        }
        let da = m.to.a as f64 - m.from.a as f64;
        let dc = m.to.c as f64 - m.from.c as f64;
        let mask = u8::from(da != 0.) + 2 * u8::from(dc != 0.);
        if mask == 0 {
            active = false;
            continue;
        }
        let feed = u8::from((1..=3).contains(&m.kind) && m.rpm > 0.);
        let simultaneous = mask == 3 && feed == 1 && m.from.pos != m.to.pos;
        let dt = m.end - m.start;
        seconds[0] += if da != 0. { dt } else { 0. };
        seconds[1] += if dc != 0. { dt } else { 0. };
        seconds[2] += dt;
        if simultaneous && (m.from.axis() - m.to.axis()).length_squared() > 1e-12 {
            seconds[3] += dt;
            joint += 1;
        }
        // A pure rotary feed is not simultaneous linear + rotary cutting.
        let mode = if mask == 3 && feed == 1 && !simultaneous {
            2
        } else {
            feed
        };
        if let Some(r) = runs
            .last_mut()
            .filter(|r| active && r.4 == mask && r.5 == mode)
        {
            r.1 = m.end;
            r.3 = m.line;
            r.6 += da;
            r.7 += dc;
        } else {
            runs.push((m.start, m.end, m.line, m.line, mask, mode, da, dc));
            ranges.push([m.from.a as f64, m.from.a as f64, 0.]);
        }
        let range = ranges.last_mut().unwrap();
        range[0] = range[0].min(m.to.a as f64);
        range[1] = range[1].max(m.to.a as f64);
        range[2] += dc.abs();
        active = true;
    }
    json!({"runs":runs,"ranges":ranges,"seconds":seconds,"phases":phases,"joint_segments":joint})
}

// Differentiate the same A(C(p+offset)) transform used by Setup::fixture.
// Include the centripetal and Coriolis terms for a rotating work coordinate.
pub(crate) fn rates(s: &Setup, m: &Motion, p: Point, t: f64) -> [f64; 10] {
    let (v, a) = m.path_rates(t, s.accel);
    let da = (m.to.a as f64 - m.from.a as f64).to_radians();
    let dc = (m.to.c as f64 - m.from.c as f64).to_radians();
    let c = DMat3::from_rotation_z((p.c as f64).to_radians());
    let x = DMat3::from_rotation_x((p.a as f64).to_radians());
    let q = c
        * (p.pos.as_dvec3()
            + DVec3::Z * f64::from(s.height + s.lift() + crate::machine::PIVOT_DEPTH));
    let dp = c * (m.to.pos.as_dvec3() - m.from.pos.as_dvec3());
    let wc = DVec3::Z * dc;
    let wa = DVec3::X * da;
    let u = dp + wc.cross(q);
    let tangent = x * (u + wa.cross(q));
    let curvature = x * (wc.cross(dp + u) + wa.cross(2. * u + wa.cross(q)));
    let d = tangent * v;
    let dd = tangent * a + curvature * v * v;
    [
        d.x,
        d.y,
        d.z,
        da.to_degrees() * v,
        dc.to_degrees() * v,
        dd.x,
        dd.y,
        dd.z,
        da.to_degrees() * a,
        dc.to_degrees() * a,
    ]
}
