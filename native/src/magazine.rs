//! Umbrella magazine. All pockets and cutters are built once for a job.
//! The fork's upper land supports the toolholder at gauge + 9.5 mm.
use crate::{
    atc::*,
    mesh::*,
    program::{Program, Setup},
};
use glam::{vec3, Mat4, Vec3};
use std::f32::consts::FRAC_PI_2;

pub const START: usize = 23;
pub const TOOLS: usize = START + 3;
pub const COUNT: usize = TOOLS + POCKETS;

/// Trace the same gauge planes and pocket occupancy used for drawing.
/// No geometry or material is replaced when moving across a transfer.
pub fn station(sim: &crate::sim::Simulation, state: &crate::sim::State) -> serde_json::Value {
    let (s, p) = (&sim.setup, &sim.program);
    let t = state.movement.tool;
    let mounted = state.spindle_tool();
    let models = transforms(p, s, t, state.changer);
    let pocket_ids: Vec<_> = p
        .magazine
        .iter()
        .map(|&j| (Some(j) != mounted).then_some(s.tools[j].id))
        .collect();
    let seats: Vec<_> = p
        .magazine
        .iter()
        .enumerate()
        .map(|(i, &j)| {
            let contact = models[i + 3].transform_point3(Vec3::Z * s.tools[j].length);
            contact.to_array()
        })
        .collect();
    let tip = crate::machine::Pose::new(s, state.point).tip;
    let gauge = tip + Vec3::Z * mounted.map_or(0., |i| s.tools[i].length);
    serde_json::json!({
        "time":state.time,"line":state.movement.line,"alarm":state.alarm,
        "removed":sim.stock.removed,"rpm":state.movement.rpm,"coolant":state.movement.coolant,
        "spindle":mounted.map(|i|s.tools[i].id),"gauge":gauge.to_array(),
        "tcp":mounted.map(|_|tip.to_array()),"pockets":pocket_ids,"seats":seats,
        "slide":state.changer.map_or(0.,|v|v.slide),"hub":models[1].w_axis.truncate().to_array(),
    })
}

pub fn transforms(
    p: &Program,
    s: &Setup,
    current: usize,
    cycle: Option<Exchange>,
) -> [Mat4; 3 + POCKETS] {
    let pockets = p.pockets;
    let angular = step(pockets);
    let rad = radius(pockets);
    let pocket = p
        .magazine
        .iter()
        .position(|&i| i == current)
        .unwrap_or_default();
    let (slide, angle) = cycle.map_or((0., -angular * pocket as f32), |e| (e.slide, e.angle));
    let x = PARK_X + (STATION_X - rad - PARK_X) * slide;
    let base = Mat4::from_translation(vec3(x, 0., SEAT_Z));
    let rotor = base * Mat4::from_rotation_z(angle);
    let mut models = [Mat4::IDENTITY; 3 + POCKETS];
    models[1] = base;
    models[2] = rotor;
    for (slot, &index) in p.magazine.iter().enumerate() {
        models[slot + 3] = rotor
            * Mat4::from_rotation_z(angular * slot as f32)
            * Mat4::from_translation(vec3(rad, 0., -s.tools[index].length));
    }
    models
}

pub fn bracket() -> Mesh {
    let mut m = Mesh::default();
    // Bolted to the left service wall. Slide beam travels above the cutters.
    m.casting(vec3(-425., 0., 309.), vec3(14., 118., 118.), 3., SLATE);
    for sign in [-1., 1.] {
        for z in [267., 351.] {
            m.at(
                Mat4::from_translation(vec3(-418., sign * 48., z))
                    * Mat4::from_rotation_y(FRAC_PI_2),
                |m| m.bolt(0., 0., 0., 3.6),
            );
        }
    }
    m.casting(vec3(-344., 0., 307.), vec3(148., 82., 57.), 4., GRAPHITE);
    m.casting(vec3(-346., 0., 341.), vec3(152., 87., 11.), 2., ALLOY);
    for sign in [-1., 1.] {
        m.casting(
            vec3(-341., sign * 43., 309.),
            vec3(133., 4., 36.),
            1.,
            SLATE,
        );
        m.block(vec3(-341., sign * 45.2, 319.), vec3(126., 0.8, 3.), TEAL);
        for z in [297., 311.] {
            m.block(vec3(-344., sign * 45., z), vec3(100., 1., 4.), BLACK);
        }
        m.casting(
            vec3(-344., sign * 20., 276.),
            vec3(148., 11., 5.),
            1.,
            STEEL,
        );
    }
    m
}

pub fn slide() -> Mesh {
    let mut m = Mesh::default();
    m.casting(vec3(-39., 0., 45.), vec3(118., 58., 21.), 2.8, ALLOY);
    m.casting(vec3(-39., 0., 33.), vec3(118., 53., 4.), 1.3, GRAPHITE);
    for sign in [-1., 1.] {
        m.casting(vec3(-45., sign * 29., 45.), vec3(82., 2., 8.), 0.7, SATIN);
    }
    m.lathe(22., 9., 0., 23., 24., STEEL, 64);
    m.lathe(18., 4., 0., 18., 18., BLACK, 64);
    m.lathe(14., 4., 0., 16., 16., STEEL, 64);
    m
}

fn digit(m: &mut Mesh, d: usize, cx: f32, cy: f32, scale: f32) {
    let bits = [0x3f, 0x06, 0x5b, 0x4f, 0x66, 0x6d, 0x7d, 0x07, 0x7f, 0x6f][d % 10];
    for (i, (x, y)) in [
        (-3., 0.),
        (-1.5, 2.),
        (1.5, 2.),
        (3., 0.),
        (1.5, -2.),
        (-1.5, -2.),
        (0., 0.),
    ]
    .into_iter()
    .enumerate()
    {
        if bits & (1 << i) != 0 {
            let size = if y == 0. {
                vec3(0.76 * scale, 4.3 * scale, 0.25)
            } else {
                vec3(2.8 * scale, 0.76 * scale, 0.25)
            };
            m.block(vec3(cx + x * scale, cy + y * scale, 15.12), size, IVORY);
        }
    }
}

fn number(m: &mut Mesh, n: usize, cx: f32) {
    // Seven-segment pocket numbers (1..=16), read from outside the rim.
    let val = n + 1;
    m.casting(vec3(cx, 0., 14.5), vec3(10., 12., 1.1), 0.4, BLACK);
    if val < 10 {
        digit(m, val, cx, 0., 1.0);
    } else {
        digit(m, val / 10, cx, -2.5, 0.65);
        digit(m, val % 10, cx, 2.5, 0.65);
    }
}

pub fn rotor(p: &Program, s: &Setup) -> Mesh {
    let pockets = p.pockets;
    let angular = step(pockets);
    let rad = radius(pockets);
    let rim = if pockets > DEFAULT_POCKETS { 66. } else { 48. };
    let mut m = Mesh::default();
    m.ring(-1., 15., 0., rim, GRAPHITE);
    m.ring(-2.5, 1.5, 0., rim - 2., INOX);
    m.ring(-5., 2.5, 0., 29., SLATE);
    m.ring(-6., 1., 0., 20., STEEL);
    m.ring(0.3, 2., rim - 0.4, rim + 0.7, TEAL);
    m.ring(11.5, 1.4, rim - 0.3, rim + 0.7, STEEL);
    m.ring(14., 1.4, 27., 34., ALLOY);
    for i in 0..pockets {
        let hr = p.magazine.get(i).map_or(13., |&j| s.tools[j].holder / 2.);
        m.at(Mat4::from_rotation_z(i as f32 * angular), |m| {
            m.bolt(30.5, 0., 15.4, 1.7);
            m.bolt(rim - 9., 9., 14., 1.35);
            number(m, i, rim - 5.);
            let end = rad - hr;
            let arm_start = rim - 2.;
            if end > arm_start + 1. {
                m.casting(
                    vec3((arm_start + end) * 0.5, 0., 7.5),
                    vec3(end - arm_start, 14., 4.),
                    0.9,
                    STEEL,
                );
            }
            for sign in [-1., 1.] {
                // Both fingers enter the collar groove from the open side.
                for j in 0..10 {
                    let a = (j as f32 + 0.5) * FRAC_PI_2 / 10.;
                    let r = hr + 0.25;
                    let center = vec3(rad - r * a.cos(), sign * r * a.sin(), 7.5);
                    m.at(
                        Mat4::from_translation(center) * Mat4::from_rotation_z(-sign * a),
                        |m| {
                            m.casting(Vec3::ZERO, vec3(4., r * 0.16 + 0.6, 4.), 0.18, ANODIZED);
                        },
                    );
                }
                m.casting(
                    vec3(rad + 5., sign * (hr + 0.25), 7.5),
                    vec3(10.4, 4., 4.),
                    0.45,
                    SLATE,
                );
                m.casting(
                    vec3(rad + 10.4, sign * (hr + 0.25), 7.5),
                    vec3(2., 3.9, 3.9),
                    0.45,
                    GOLD,
                );
            }
        });
    }
    m
}
