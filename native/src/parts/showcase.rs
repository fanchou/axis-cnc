//! Cylindrical simultaneous machining. Cylindrical coordinates here describe
//! the *ball centre* in stock space. The interpreter consumes tip coordinates.
use crate::program::{Point, Setup};
use glam::{vec2, vec3, Vec2};
use std::fmt::Write;

// Nominal R6 and Ø18 cutters with a small finishing allowance on each
// flank. Keep the programmed ball centre on the designed sweep.
const BALL: f32 = 5.99;
const ROUGH_R: f32 = 8.985;
const ARC: f32 = 3. * std::f32::consts::FRAC_PI_2;

fn contact(radius: f32, z: f32, angle: f32, tilt: f32, lead: f32) -> Point {
    let (s, c) = angle.to_radians().sin_cos();
    let mut p = Point {
        pos: vec3(radius * s, radius * c, z),
        a: tilt,
        c: angle + lead, // keep the accumulated revolutions
    };
    p.pos -= p.axis() * BALL;
    p
}

fn block(nc: &mut String, motion: &str, p: Point) {
    let v = p.pos;
    writeln!(
        nc,
        "{motion} X{:.4} Y{:.4} Z{:.4} A{:.4} C{:.4}",
        v.x, v.y, v.z, p.a, p.c
    )
    .unwrap();
}

// Clear the surface along the current tool axis before traversing. On the
// horizontal pass, returning directly to the axis would cross uncut stock.
fn stroke(nc: &mut String, steps: usize, path: impl Fn(f32) -> Point) {
    let begin = path(0.);
    let clear = |p: Point| Point {
        pos: p.pos + p.axis() * 13.,
        ..p
    };
    let entry = clear(begin);
    block(
        nc,
        "G0",
        Point {
            pos: entry.pos.with_z(18.),
            ..entry
        },
    );
    block(nc, "G0", entry);
    block(nc, "G1 F680", begin);
    for i in 1..=steps {
        block(nc, "G1 F820", path(i as f32 / steps as f32));
    }
    let end = clear(path(1.));
    block(nc, "G1 F1500", end);
    block(
        nc,
        "G0",
        Point {
            pos: end.pos.with_z(18.),
            ..end
        },
    );
}

// Arc-length offset around the edge of the shoulder. Use the tangent of
// the offset curve and lean the spindle inside the exposed ball hemisphere.
fn shoulder(r: f32, z: f32, d: f32) -> (f32, f32, f32) {
    let roll = (d / ARC).clamp(0., 1.);
    let (sn, cs) = (roll * std::f32::consts::FRAC_PI_2).sin_cos();
    let tilt = if d < 0. {
        20. + 7. * (d * 0.24).sin()
    } else if d < ARC {
        20. + 52. * roll
    } else {
        77. + 13. * ((d - ARC) * 0.25 - (5_f32 / 13.).asin()).sin()
    };
    (
        r + d.min(0.) + 3. * sn,
        z - (d - ARC).max(0.) + 3. * cs,
        tilt,
    )
}

fn spiral(t: f32, start: usize) -> Point {
    let (r, z, tilt) = shoulder(21., 0., -6. + t * (43. + ARC));
    let angle = 450. * t + 540. * start as f32;
    contact(r, z, angle, tilt, 9. * (angle * 2.).to_radians().sin())
}

fn barrel(t: f32, lane: usize) -> Point {
    let angle = 360. * t;
    let (sn, cs) = (angle * 2.).to_radians().sin_cos();
    contact(
        33.8,
        -21. - 19. * lane as f32 + 7. * cs,
        angle + 360. * lane as f32,
        72. + 18. * cs,
        8. * sn,
    )
}

fn flute(t: f32, index: usize) -> Point {
    let d = -20. + (39. + ARC) * t;
    let (r, z, tilt) = shoulder(47., -9., d);
    let h = d.min(ARC);
    let mut twist = 29. + 0.48 * (20. + h) + 2.3 * (0.5 * (h + 6.)).exp().ln_1p();
    if d > ARC {
        let u = (0.8 - (d - ARC) / 10.).max(0.);
        twist += (((1. - u * u).sqrt() - 0.6) * 10. / 47.).to_degrees();
    }
    let c = 90. - twist + 60. * index as f32;
    contact(r, z, c, tilt, 13. * (t * std::f32::consts::TAU).sin())
}

fn change(nc: &mut String, t: usize, rpm: usize) {
    writeln!(nc, "G0 Z15\nG0 X0 Y0\nM9\nM5\nT{t} M6\nS{rpm} M3\nM8").unwrap();
}

// Cut the annuli from outside in. Each pass runs off the blank before
// changing depth. Leave just the chord error of the interpolated OD arcs.
fn profile(nc: &mut String, blank: f32, steps: &[(f32, f32)]) {
    let outside = blank + 11.;
    writeln!(nc, "(分层铣削外圆和轴肩)\nG0 X{outside} Y0").unwrap();
    let mut depth = 0_f32;
    for &(r, floor) in steps {
        while depth < floor {
            depth = (depth + 6.).min(floor);
            writeln!(nc, "G0 Z-{depth}").unwrap();
            let mut edge = blank;
            while edge > r {
                edge = (edge - 11.).max(r);
                let center = edge + ROUGH_R + 0.012;
                writeln!(nc, "G1 X{center:.4} F960\nG3 I-{center:.4} J0 F1320").unwrap();
            }
            writeln!(nc, "G1 X{outside} F1600").unwrap();
        }
    }
    nc.push_str("G0 Z15\n");
}

// Six circular passages. Feed from the open rim, leaving a rounded blind
// end where each blade joins the hub. Reverse along the same arc to retract.
fn vane(nc: &mut String, k: usize) -> Vec2 {
    let rotation = Vec2::from_angle((k as f32 * 60.).to_radians());
    let center = rotation.rotate(vec2(25., 0.) - Vec2::from_angle(-72_f32.to_radians()) * 35.);
    let at = |a: f32| center + rotation.rotate(Vec2::from_angle((a - 90.).to_radians()) * 35.);
    let p = at(102.);
    let q = at(18.);
    writeln!(nc, "(第 {} 条弧形流道)\nG0 X{:.5} Y{:.5}", k + 1, p.x, p.y).unwrap();
    for depth in [15, 21, 27, 33, 39, 45, 46] {
        writeln!(nc,"G0 Z-{depth}\nG2 X{:.5} Y{:.5} I{:.5} J{:.5} F780\nG3 X{:.5} Y{:.5} I{:.5} J{:.5} F1380",
        q.x,q.y,center.x-p.x,center.y-p.y,p.x,p.y,center.x-q.x,center.y-q.y).unwrap();
    }
    nc.push_str("G0 Z15\n");
    at(56.)
}

// Centre-cutting flat end mills. Peck and withdraw on the same axis.
// The through cut ends on the carrier face. Do not overtravel into it.
fn bore(nc: &mut String, center: Vec2, entry: f32, bottom: f32, peck: f32, feed: u32) {
    let mut z = entry;
    writeln!(
        nc,
        "G0 X{:.5} Y{:.5}\nG0 Z{:.3}",
        center.x,
        center.y,
        2. - entry
    )
    .unwrap();
    loop {
        z = (z + peck).min(bottom);
        writeln!(nc, "G1 Z-{z:.3} F{feed}").unwrap();
        if z == bottom {
            break;
        }
        writeln!(nc, "G1 Z{:.3} F1250\nG1 Z{:.3}", 1. - entry, 1. - z).unwrap();
    }
    nc.push_str("G1 Z15 F1600\n");
}

mod blisk;

fn rotary_setup(diameter: f32, height: f32, material: &str) -> Setup {
    let mut setup = Setup {
        width: diameter,
        depth: diameter,
        height,
        round: true,
        pitch: 0.20,
        jaw: 0.,
        bonded: true,
        material: material.into(),
        ..Setup::default()
    };
    setup.drive.full_tilt = true;
    setup.resolve_material().unwrap();
    let template = setup.tools[0].clone();
    let tool = |id, diameter, flute, length, holder, teeth, ball| crate::program::Tool {
        id,
        diameter,
        flute,
        length,
        holder,
        teeth,
        ball,
        ..template.clone()
    };
    setup.tools = vec![
        tool(1, ROUGH_R * 2., height - 8., height + 6., 24., 4, false),
        tool(2, 11.98, height + 2., height + 10., 24., 2, false),
        tool(3, 5.98, height - 2., height + 6., 16., 2, false),
        tool(4, BALL * 2., 27., 100., 24., 2, true),
    ];
    setup
}

pub(super) fn program(id: usize) -> (Setup, String) {
    if id == 25 {
        return blisk::program();
    }
    let steps: &[(f32, f32)] = match id {
        22 => &[(21., 46.), (25., 54.), (28., 62.), (30., 70.)],
        23 => &[(18., 6.), (30., 56.), (32., 68.)],
        24 => &[(15., 9.), (47., 46.)],
        _ => unreachable!(),
    };
    let (diameter, height, cbore, depth, material) = match id {
        22 => (80., 80., 8.5, 5, "brass"),
        23 => (80., 80., 11., 4, "aluminum"),
        _ => (104., 54., 10., 4, "brass"),
    };
    let setup = rotary_setup(diameter, height, material);
    let mut nc = format!(
        "({} · Ø{diameter} × {height} · 粘接底板)\nG21 G17 G90 G94\nS11500 M3\nM8\n",
        super::CATALOG[id].1
    );
    profile(&mut nc, diameter * 0.5, steps);
    let mut bolts = Vec::new();
    for k in 0..6 {
        let u = k as f32 * 60.;
        let at = |a: f32, r: f32| Vec2::from_angle((u + a).to_radians()) * r;
        match id {
            22 => bolts.push((at(0., 35.), 70.)),
            23 => {
                bolts.push((at(0., 36.), 68.));
                bolts.push((at(30., 22.), 6.));
            }
            _ => bolts.push((vane(&mut nc, k), 46.)),
        }
    }
    change(&mut nc, 2, 12000);
    nc.push_str("(中心通孔与沉台)\n");
    bore(&mut nc, Vec2::ZERO, 0., height, 7., 180);
    // Both the bore and the counterbore retain 0.01 mm radially.
    let orbit = cbore - 6.;
    writeln!(
        nc,
        "G0 Z2\nG1 Z-{depth} F240\nG1 X{orbit} F450\nG3 I-{orbit} J0 F720\nG1 X0\nG1 Z15 F1200"
    )
    .unwrap();
    change(&mut nc, 3, 15000);
    nc.push_str("(安装孔组)\n");
    for (p, entry) in bolts {
        bore(&mut nc, p, entry, height, 5., 40);
    }
    change(&mut nc, 4, 15000);
    nc.push_str("(球刀 R5.99 · 连续五轴精加工)\n");
    match id {
        22 => {
            for start in 0..2 {
                stroke(&mut nc, 1000, |t| spiral(t, start));
            }
        }
        23 => {
            for lane in 0..2 {
                stroke(&mut nc, 720, |t| barrel(t, lane));
            }
        }
        _ => {
            for k in 0..6 {
                stroke(&mut nc, 300, |t| flute(t, k));
            }
        }
    }
    nc.push_str("G0 A0\nG0 X0 Y0 Z25\nM9\nM5\nM30\n");
    (setup, nc)
}
