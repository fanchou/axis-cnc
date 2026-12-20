//! Flank-mill each passage of an integrally bladed rotor from both sides.
//! The helical root is the trajectory of the ball centre. The orientation
//! of the straight flute above it generates the two different blade skins.
use super::{block, bore, change, profile, rotary_setup, Point, Setup};
use glam::{vec3, Vec2};
use std::fmt::Write;

const R: f32 = 5.984;
const COUNT: usize = 12;
const HEIGHT: f32 = 66.;

fn flank(index: usize, d: f32, lead: f32, offset: f32) -> Point {
    let phase = (index as f32 * 360. / COUNT as f32).to_radians() + 0.023 * (d - 8.);
    let (sn, cs) = phase.sin_cos();
    let mut p = Point {
        pos: vec3(34. * cs, 34. * sn, -d),
        a: 90. - 22. * (52. - d) / 56.,
        c: 90. - phase.to_degrees() + 5. - 35. * (d + 4.) / 56. - lead,
    };
    p.pos += p.axis() * (offset - R);
    p
}

fn passages(nc: &mut String) {
    // Radial roughing allowances are taken along the local spindle axis.
    // Connect passes in the air, above the rim or in the turned back recess.
    for index in 0..COUNT {
        writeln!(nc, "(第 {} 流道 · 两层开粗与双侧精铣)", index + 1).unwrap();
        let passes = [
            (20., -6.7, -4., 52., 110),
            (9., 6.7, 52., -4., 140),
            (0., -6.7, -4., 52., 120),
            (0., 6.7, 52., -4., 190),
        ];
        for (offset, lead, start, stop, feed) in passes {
            let at = |d| flank(index, d, lead, offset);
            let entry = at(start);
            if offset == 20. {
                block(
                    nc,
                    "G0",
                    Point {
                        pos: entry.pos.with_z(15.),
                        ..entry
                    },
                );
            }
            block(nc, "G0", entry);
            let motion = format!("G1 F{feed}");
            for step in 1..=280 {
                block(nc, &motion, at(start + (stop - start) * step as f32 / 280.));
            }
        }
        nc.push_str("G0 Z15\n");
    }
}

fn counterbore(nc: &mut String, center: Vec2, depth: f32, radius: f32) {
    let x = center.x;
    let y = center.y;
    writeln!(nc,"G0 X{x:.5} Y{y:.5}\nG0 Z2\nG1 Z-{depth} F120\nG1 X{:.5} F110\nG3 I-{radius:.5} J0 F180\nG1 X{x:.5}\nG1 Z15 F1100",x+radius).unwrap();
}

pub(super) fn program() -> (Setup, String) {
    let mut setup = rotary_setup(120., HEIGHT, "aluminum");
    setup.drive.riser_26 = true;
    setup.tools[2].flute = HEIGHT + 1.;
    let tool = &mut setup.tools[3];
    tool.flute = 45.;
    tool.diameter = R * 2.;
    tool.length = 100.;
    let mut nc = String::from(
        "(十二叶整体涡轮盘 · 铝合金 Ø120 × 66 · 背面轴颈)\nG21 G17 G90 G94\nS11500 M3\nM8\n",
    );
    profile(&mut nc, 60., &[(21., 14.), (24., 26.)]);
    nc.push_str(
        "G0 Z25\nG0 X0 Y-100\nM9\nM5\nAXIS_FLIP_X\n(翻面 · 正面轮毂)\nG0 X0 Y0\nS11500 M3\nM8\n",
    );
    profile(&mut nc, 60., &[(21., 9.)]);
    change(&mut nc, 2, 13500);
    nc.push_str("(中心孔与定位沉台)\n");
    bore(&mut nc, Vec2::ZERO, 0., HEIGHT, 6., 150);
    counterbore(&mut nc, Vec2::ZERO, 5., 3.5);
    change(&mut nc, 3, 17000);
    nc.push_str("(节圆 Ø32 · 八个带沉台的通孔)\n");
    for k in 0..8 {
        let p = Vec2::from_angle((45. * k as f32).to_radians()) * 16.;
        bore(&mut nc, p, 0., HEIGHT, 5., 46);
        counterbore(&mut nc, p, 3., 0.8);
    }
    change(&mut nc, 4, 17500);
    passages(&mut nc);
    nc.push_str("G0 Z18\nG0 A0\nG0 X0 Y0 Z25\nM9\nM5\nM30\n");
    (setup, nc)
}
