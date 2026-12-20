//! Opposed turnover heads on the raised rotary fixture. Dimensions in mm.
use crate::{
    mesh::{Mesh, GRAPHITE, MILL_FINISH, RUBBER, SLATE, STEEL},
    program::{Motion, Setup},
    smoothstep,
    stock::Stock,
};
use glam::{vec3, Mat4};
use std::f32::consts::{FRAC_PI_2, PI};

pub fn enabled(s: &Setup) -> bool {
    s.round && s.bonded && s.drive.full_tilt && s.drive.riser_26
}

pub fn lift(depth: f32, height: f32) -> f32 {
    (depth.hypot(height) - height) * 0.5 + 9.
}

pub fn check(grid: &Stock, s: &Setup, m: &Motion) -> Result<(), String> {
    let swing = s.depth.hypot(s.height) * 0.5;
    let tool = &s.tools[m.tool];
    let p = m.from.pos;
    if !(100.0..=136.0).contains(&s.width) || s.height < 30. {
        return Err("工件超出翻面夹爪的行程范围".into());
    }
    // Keep the tool/holder beside the swept blank and the spindle nose above it.
    if p.y.abs() < swing + tool.diameter.max(tool.holder) * 0.5 + 3.
        || p.z + s.height + tool.length < 2. * swing + 12.
    {
        return Err("翻面前主轴与刀具未退出回转包络，请沿 Y、Z 避让".into());
    }
    let mid = -s.height * 0.5;
    for x in [0, grid.cols - 1] {
        if !grid
            .cell(x, grid.rows / 2)
            .iter()
            .any(|span| span.lo <= mid - 5. && span.hi >= mid + 5.)
        {
            return Err("翻面夹爪缺少外圆接触面".into());
        }
    }
    Ok(())
}

fn head(s: &Setup, u: f32, rise: f32) -> (f32, f32) {
    let ready = smoothstep(u / 0.055) * (1. - smoothstep((u - 0.96) / 0.04));
    let closed = smoothstep((u - 0.055) / 0.04) * (1. - smoothstep((u - 0.923) / 0.035));
    let z = 23. + ready * (s.lift() + s.height * 0.5 - 23.) + rise;
    (79. + closed * (s.width * 0.5 - 79.), z)
}

pub fn mesh(s: &Setup, u: f32, rise: f32, angle: f32) -> Mesh {
    let mut m = Mesh::default();
    let (x, z) = head(s, u, rise);
    for phi in [0., PI] {
        m.at(Mat4::from_rotation_z(phi), |m| {
            m.block(vec3(93., 0., 11.5), vec3(10., 19., 3.), GRAPHITE);
            // Telescoping column, fixed to the base even at full extension.
            let stage = (z - 20.) / 6.;
            for i in 0..6 {
                let w = 15. - i as f32 * 1.35;
                let base = 13. + i as f32 * stage;
                m.block(
                    vec3(93., 0., base + stage * 0.5),
                    vec3(w, w, stage),
                    if i % 2 == 0 { SLATE } else { STEEL },
                );
                m.block(
                    vec3(93., 0., base + stage - 0.4),
                    vec3(w + 0.6, w + 0.6, 0.8),
                    MILL_FINISH,
                );
            }
            let pivot =
                Mat4::from_translation(vec3(0., 0., z)) * Mat4::from_rotation_x(phi.cos() * angle);
            m.at(pivot, |m| {
                m.block(vec3(x + 1.5, 0., 0.), vec3(3., 14., 10.), RUBBER);
                m.block(vec3(x + 3.7, 0., 0.), vec3(1.4, 15., 11.), STEEL);
                m.at(Mat4::from_rotation_y(FRAC_PI_2), |m| {
                    m.ring(x + 4.4, 85. - x - 4.4, 0., 4.9, MILL_FINISH);
                    m.ring(85., 16., 0., 10., GRAPHITE);
                    m.ring(86., 1.6, 0., 10.4, STEEL);
                    m.ring(100., 2., 0., 10.4, STEEL);
                    m.ring(102., 1.5, 0., 7., SLATE);
                    m.ring(103.5, 0.8, 0., 4., MILL_FINISH);
                    for j in 0..4 {
                        m.at(Mat4::from_rotation_z(j as f32 * FRAC_PI_2), |m| {
                            m.block(vec3(8.5, 0., 102.25), vec3(1.6, 1.6, 0.5), GRAPHITE);
                        });
                    }
                });
            });
        });
    }
    m
}

#[test]
fn jaws_hold_stock_until_seated_and_clear_base_during_turn() {
    let (s, _) = crate::parts::example(25);
    for i in 0..=1000 {
        let u = i as f32 / 1000.;
        let (rise, angle, _) = crate::flip_pose(u, s.depth, s.height, true);
        let (x, z) = head(&s, u, rise);
        if rise > 0. {
            assert_eq!(x, s.width * 0.5);
            assert_eq!(z, s.lift() + s.height * 0.5 + rise);
        }
        let below = 0.5 * (s.depth * angle.sin().abs() + s.height * angle.cos().abs());
        assert!(s.height * 0.5 + rise + 1e-4 >= below);
        if x < 77. {
            assert!(z - 10.4 > s.lift());
        }
    }
}
