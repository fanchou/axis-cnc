//! Vertical mill. The trunnion rides on Y; the rear column carries X and Z.
//! Datum is the centre of the C platter, at its top, with A at zero.
use crate::mesh::*;
use crate::program::{Point, Setup};
use glam::{vec3, Mat4, Vec3};
use std::f32::consts::{FRAC_PI_2, TAU};

pub const PIVOT_DEPTH: f32 = 27.;
pub struct Pose {
    pub tip: Vec3,
    pub carriage: Mat4,
    pub cradle: Mat4,
    pub part: Mat4,
}
impl Pose {
    pub fn new(s: &Setup, p: Point) -> Self {
        let local = s.fixture(p);
        let tcp = local.transform_point3(p.pos);
        let carriage = Mat4::from_translation(-Vec3::Y * tcp.y);
        let pivot = Vec3::NEG_Z * PIVOT_DEPTH;
        let cradle = carriage
            * Mat4::from_translation(pivot)
            * Mat4::from_rotation_x(p.a.to_radians())
            * Mat4::from_translation(-pivot);
        Self {
            tip: vec3(tcp.x, 0., tcp.z),
            carriage,
            cradle,
            part: carriage * local,
        }
    }
}

pub const GROUND: f32 = -880.;
pub const GAUGE_LIMIT: f32 = 230.;
pub const HEAD_BOTTOM: f32 = 118.;
pub const HEAD_RADIUS: f32 = 138.;
const WAY_X: f32 = 225.;
const SIDE: f32 = 447.;
const REAR: f32 = 372.;
const X_HALF: f32 = 128.;
const Y_HALF: f32 = 111.;
const DECK_DROP: f32 = 34.;
const ARM_BASE: f32 = 216.;
const ARM_TOP: f32 = 366.;
pub const COUNT: usize = crate::magazine::COUNT;
pub fn outlet(side: f32) -> Vec3 {
    vec3(side * 25.3, -13.5, 10.4)
}

impl Pose {
    /// All elements are built once. Only these transforms, including each
    /// concertina cover between its fixed and travelling end, change per frame.
    pub fn axes(&self, gauge: f32) -> [Mat4; 8] {
        let x = self.tip.x;
        let y = self.carriage.w_axis.y;
        let mount = self.tip.z + gauge;
        let section = |p: Vec3, s: Vec3| Mat4::from_translation(p) * Mat4::from_scale(s);
        let xcover = |side: f32| {
            section(
                vec3(side * SIDE, REAR, 0.),
                vec3((x + side * (X_HALF - SIDE)) / 300., 1., 1.),
            )
        };
        let ycover = |edge: f32, side: f32| {
            section(
                vec3(0., edge, -181. - DECK_DROP),
                vec3(1., (y + side * Y_HALF - edge) / 250., 1.),
            )
        };
        let zcover = |edge: f32, height: f32| {
            section(
                vec3(x, 330., edge),
                vec3(1., 1., (mount + height - edge) / 250.),
            )
        };
        [
            self.carriage,
            Mat4::from_translation(vec3(x, 32., 0.)),
            xcover(-1.),
            xcover(1.),
            ycover(-392., -1.),
            ycover(324., 1.),
            zcover(-124., ARM_BASE),
            zcover(671., ARM_TOP),
        ]
    }
}
pub fn column() -> Mesh {
    let mut m = Mesh::default();
    m.casting(vec3(0., 447., 211.), vec3(953., 112., 889.), 14., GRAPHITE);
    m.casting(vec3(0., 383., 267.), vec3(896., 22., 783.), 3., GRAPHITE);
    for s in [-1., 1.] {
        m.casting(
            vec3(s * 432., 350., 229.),
            vec3(42., 85., 820.),
            3.,
            GRAPHITE,
        );
        m.casting(vec3(s * 430., 304., 234.), vec3(19., 7., 637.), 2., LIGHT);
    }
    m
}
pub fn base() -> Mesh {
    let mut m = Mesh::default();
    m.upright(
        vec3(0., 26., -536.),
        vec3(1054., 844., 166.),
        32.,
        9.,
        GRAPHITE,
    );
    m.casting(vec3(0., 26., -382.), vec3(1076., 860., 155.), 15., GRAPHITE);
    m.casting(vec3(0., 24., -284.), vec3(1034., 846., 64.), 9., SLATE);
    m.casting(vec3(0., 344., -199.), vec3(896., 42., 151.), 3., PLATE);
    for x in [-WAY_X, WAY_X] {
        m.casting(
            vec3(x, -24., -211. - DECK_DROP),
            vec3(106., 735., 19.),
            2.,
            BED,
        );
        for dx in [-29., 29.] {
            m.casting(
                vec3(x + dx, -24., -195. - DECK_DROP),
                vec3(21., 730., 14.),
                1.4,
                STEEL,
            );
        }
    }
    for s in [-1., 1.] {
        let x = s * 376.;
        m.casting(vec3(x, -28., -193.), vec3(136., 727., 62.), 3., RUBBER);
        for i in 0..49 {
            m.casting(
                vec3(x, -383. + i as f32 * 14.8, -162.),
                vec3(119., 9., 7.),
                1.,
                GRAPHITE,
            );
        }
        for dx in [-64., 64.] {
            m.casting(vec3(x + dx, -28., -155.), vec3(9., 728., 16.), 1., INOX);
        }
        // Brake-formed splash guards direct chips to the two screened troughs.
        m.at(
            Mat4::from_translation(vec3(s * 441., -30., -111.)) * Mat4::from_rotation_y(-s * 0.62),
            |m| {
                m.casting(Vec3::ZERO, vec3(12., 728., 133.), 2., INOX);
            },
        );
        m.casting(
            vec3(308. * s, -34., -198.),
            vec3(14., 718., 109.),
            2.,
            PLATE,
        );
    }
    m
}

// Carriage and both torque motor housings move on the Y ways. Their journals
// have the same centreline and stepped radii as the protected zones in sweep.rs.
pub fn carriage() -> Mesh {
    let mut m = Mesh::default();
    m.casting(
        vec3(0., 0., -178. - DECK_DROP),
        vec3(593., Y_HALF * 2., 34.),
        4.,
        GRAPHITE,
    );
    m.casting(
        vec3(0., -109., -176. - DECK_DROP),
        vec3(572., 6., 22.),
        1.8,
        INOX,
    );
    for s in [-1., 1.] {
        m.at(Mat4::from_scale(vec3(s, 1., 1.)), |m| {
            for x in [196., 254.] {
                for y in [-66., 66.] {
                    m.casting(
                        vec3(x, y, -188. - DECK_DROP),
                        vec3(49., 65., 15.),
                        1.5,
                        BLACK,
                    );
                }
            }
            // Stepped riser pedestals keep the A-axis trunnion clear of the
            // lowered carriage deck and Y way covers through full ±90° tilt.
            m.casting(vec3(235., 0., -184.), vec3(131., 215., 24.), 4., GRAPHITE);
            m.casting(vec3(235., 0., -155.), vec3(125., 211., 38.), 6., SLATE);
            m.casting(vec3(235., 0., -135.), vec3(119., 205., 6.), 1.5, STEEL);
            // The two machined cheeks flank a rolled, splash-tight motor
            // housing. Keep its crown under Z=53 in the support envelope.
            m.at(Mat4::from_rotation_z(FRAC_PI_2), |m| {
                for (x, w, r, b, mat) in [
                    (239., 104., 76., 4., MILL_FINISH),
                    (193., 9., 78., 1.4, INOX),
                    (285., 8., 78., 1.4, INOX),
                    (294., 7., 73., 1., GRAPHITE),
                ] {
                    let mut arch = vec![(-97., -134.), (97., -134.)];
                    for i in 0..=48 {
                        let angle = 0.185 + (std::f32::consts::PI - 0.37) * i as f32 / 48.;
                        arch.push((r * angle.cos(), r * angle.sin() - PIVOT_DEPTH));
                    }
                    m.profile(&arch, -x, w, b, mat);
                }
                for x in [201., 278.] {
                    m.at(
                        Mat4::from_translation(vec3(0., -x, -PIVOT_DEPTH))
                            * Mat4::from_rotation_x(FRAC_PI_2),
                        |m| {
                            m.lathe(0., 1.8, 73., 76.5, 76.5, GRAPHITE, 96);
                        },
                    );
                }
            });
            m.at(
                Mat4::from_translation(vec3(0., 0., -PIVOT_DEPTH))
                    * Mat4::from_rotation_y(FRAC_PI_2),
                |m| {
                    for (x, w, r, mat) in [
                        (151., 10., 29., STEEL),
                        (161., 9., 38., BLACK),
                        (170., 10., 49., STEEL),
                        (180., 7., 61., SLATE),
                        (187., 7., 73., INOX),
                        (194., 6., 76., GRAPHITE),
                        (296., 6., 67., BLACK),
                        (302., 7., 61., INOX),
                    ] {
                        m.lathe(x, w, 0., r, r, mat, 76);
                    }
                    m.lathe(309., 1., 48., 57., 57., STEEL, 64);
                    m.lathe(309., 3., 0., 42., 39., GRAPHITE, 64);
                    for i in 0..12 {
                        let a = TAU * i as f32 / 12.;
                        m.bolt(51. * a.cos(), 51. * a.sin(), 310., 3.1);
                        m.at(
                            Mat4::from_translation(vec3(55. * a.cos(), 55. * a.sin(), 180.))
                                * Mat4::from_rotation_y(TAU / 2.),
                            |m| m.bolt(0., 0., 0., 2.9),
                        );
                    }
                },
            );
            m.at(
                Mat4::from_translation(vec3(239., -86., -77.)) * Mat4::from_rotation_x(-0.188),
                |m| {
                    m.panel(Vec3::ZERO, vec3(71., 3.5, 85.), 7., 1., GRAPHITE);
                    m.panel(vec3(0., -2., 0.), vec3(69., 2., 82.), 6., 0.7, INOX);
                    for x in [-26., 26.] {
                        for z in [-33., 33.] {
                            m.screw(x, -3., z, 2.55);
                        }
                    }
                    m.front(vec3(0., -3., -5.), |m| {
                        m.lathe(0., 1., 0., 18., 18., GRAPHITE, 40);
                        m.lathe(1., 2., 0., 16., 16., STEEL, 40);
                        m.lathe(3., 1., 0., 10., 10., SLATE, 6);
                        m.lathe(4., 0.5, 0., 6., 6., BLACK, 6);
                    });
                    m.casting(vec3(0., -3., 26.), vec3(24., 1.2, 3.), 0.4, BLACK);
                },
            );
            // Route both lines at the rear of the saddle, clear of the
            // operator's access and of the moving front way cover.
            m.at(Mat4::from_scale(vec3(1., -1., 1.)), |m| {
                m.casting(vec3(263., -101., -120.), vec3(51., 19., 24.), 2.4, GRAPHITE);
                m.casting(vec3(256., -81., 4.), vec3(47., 12., 20.), 2.2, SLATE);
                for row in [0., 1.] {
                    let x = 248. + 16. * row;
                    let curve = |j: f32| {
                        let t = j / 24.;
                        let bend = (std::f32::consts::PI * t).sin();
                        vec3(
                            x + 9. * (1. - t) + bend * 26.,
                            -124. + 24. * t - (36. + row * 6.) * bend,
                            -120. + 124. * t * t * (3. - 2. * t),
                        )
                    };
                    for i in 0..24 {
                        let mat = match i {
                            2 | 21 => STEEL,
                            3 | 20 if row == 0. => BLUE,
                            _ => RUBBER,
                        };
                        m.line(
                            curve(i as f32),
                            curve((i + 1) as f32),
                            if i == 2 || i == 21 { 4.55 } else { 4. },
                            mat,
                        );
                    }
                    for i in [0., 24.] {
                        m.front(curve(i) + Vec3::Y * 14., |m| {
                            m.lathe(0., 7., 0., 7.4, 7.4, STEEL, 6);
                            m.lathe(7., 3., 0., 5.9, 5.9, GOLD, 16);
                            m.lathe(10., 6., 0., 5.6, 5.6, INOX, 24);
                        });
                    }
                }
            });
        });
    }
    m
}
pub fn cradle() -> Mesh {
    let mut m = Mesh::default();
    for (z, h, r, mat) in [
        (-79., 9., 118., GRAPHITE),
        (-70., 10., 139., SLATE),
        (-60., 5., 144., INOX),
        (-55., 21., 146., GRAPHITE),
        (-34., 4., 146., STEEL),
        (-30., 3., 145., BLACK),
        (-27., 6., 146., SLATE),
        (-21., 2., 142., RUBBER),
    ] {
        m.ring(z, h, 0., r, mat);
    }
    for s in [-1., 1.] {
        m.casting(vec3(s * 131., 0., -43.), vec3(36., 103., 46.), 5., SLATE);
        m.at(
            Mat4::from_translation(vec3(s * 140., 0., -PIVOT_DEPTH))
                * Mat4::from_rotation_y(s * FRAC_PI_2),
            |m| {
                m.lathe(0., 11., 0., 20., 20., STEEL, 56);
            },
        );
    }
    for i in 0..18 {
        let a = i as f32 * TAU / 18.;
        m.at(Mat4::from_rotation_z(a), |m| {
            m.screw(0., -145.8, -44., 2.7);
            if i == 0 {
                m.block(vec3(0., -146., -28.), vec3(2., 1., 12.), LABEL);
            }
        });
    }
    m
}

pub fn saddle() -> Mesh {
    let mut m = Mesh::default();
    m.casting(vec3(0., 329., 274.), vec3(256., 52., 804.), 6., PLATE);
    for s in [-1., 1.] {
        m.casting(vec3(s * 115., 303., 274.), vec3(27., 36., 797.), 3., SLATE);
        m.casting(vec3(s * 106., 287., 274.), vec3(12., 9., 790.), 1.5, STEEL);
        m.casting(vec3(s * 125., 284., 274.), vec3(6., 6., 785.), 0.8, RUBBER);
        for i in 0..14 {
            m.screw(s * 116., 284., i as f32 * 56. - 93., 2.35);
        }
    }
    m
}
pub fn x_cover() -> Mesh {
    let mut m = Mesh::default();
    for n in 0..9 {
        let x = (n as f32 + 0.5) * 300. / 9.;
        let y = -(n as f32) * 1.65;
        m.casting(vec3(x, y, 267.), vec3(300. / 9. + 0.7, 7., 786.), 1., SATIN);
        m.block(vec3(x + 16., y - 4., 267.), vec3(2.2, 2., 786.), GRAPHITE);
        m.block(vec3(x + 14., y - 4., 267.), vec3(1.2, 1.9, 786.), STEEL);
    }
    m
}
pub fn y_cover() -> Mesh {
    let mut m = Mesh::default();
    for n in 0..11 {
        let y = (n as f32 + 0.5) * 250. / 11.;
        let h = n as f32 * 1.45;
        m.casting(vec3(0., y, h), vec3(602., 250. / 11. + 0.6, 6.5), 1., INOX);
        m.block(vec3(0., y - 10.75, h + 3.1), vec3(598., 2.4, 1.2), RUBBER);
        m.block(vec3(0., y - 8.8, h + 3.55), vec3(597., 1.8, 0.7), STEEL);
    }
    m
}
pub fn z_cover() -> Mesh {
    let mut m = Mesh::default();
    for i in 0..20 {
        let z = i as f32 * 12.5;
        for s in [-1., 1.] {
            m.at(
                Mat4::from_translation(vec3(0., -6., z + 6.25 + s * 3.125))
                    * Mat4::from_rotation_x(-s * 1.08),
                |m| m.block(Vec3::ZERO, vec3(202., 1.7, 13.9), GRAPHITE),
            );
        }
        m.block(vec3(0., -12.3, z + 6.25), vec3(201., 1., 0.8), BED);
    }
    m
}

// Relative to the tool gauge plane. The rear box rides on vertical guides,
// and the spindle cartridge is bolted to its underside.
pub fn head() -> Mesh {
    let mut m = Mesh::default();
    for (z, h, r, t, mat) in [
        (14., 6., 15., 21., STEEL),
        (20., 3., 22., 22., BLACK),
        (23., 9., 23., 27., STEEL),
        (32., 5., 28., 28., GRAPHITE),
        (37., 4., 29., 29., STEEL),
        (41., 10., 30., 35., SLATE),
        (51., 6., 35., 35., STEEL),
        (57., 3., 35., 35., RUBBER),
        (60., 9., 36., 36., STEEL),
        (69., 4., 36., 36., BLACK),
        (73., 28., 37., 37., PLATE),
        (101., 5., 38., 38., STEEL),
        (106., 4., 43., 43., SLATE),
        (110., 8., 45., 45., STEEL),
    ] {
        // Matching spindle socket for the holder pilot and retention knob.
        m.lathe(z, h, if z < 23. { 5.2 } else { 0. }, r, t, mat, 88);
    }
    for i in 0..12 {
        m.at(Mat4::from_rotation_z(i as f32 * TAU / 12.), |m| {
            m.at(
                Mat4::from_translation(vec3(0., -40., 110.)) * Mat4::from_rotation_x(TAU * 0.5),
                |m| m.bolt(0., 0., 0., 2.2),
            );
            m.block(vec3(0., -37., 86.), vec3(3.4, 0.55, 18.), SLATE);
        });
    }
    // Two segmented coolant lines. Each segment uses the same line of
    // centres as its ferrules and locates within the spindle collision radius.
    for side in [-1., 1.] {
        let path = |i: f32| {
            let t = i / 11.;
            vec3(
                side * (30. + 9. * (std::f32::consts::PI * t).sin() - 3. * t * t * t),
                -19. + 4. * t * t,
                73. - 56. * t,
            )
        };
        let start = path(0.);
        m.line(
            start * vec3(0.74, 0.74, 1.),
            start + vec3(side * 4., -2., 0.),
            5.1,
            GOLD,
        );
        for j in 0..11 {
            let (a, b) = (path(j as f32), path(j as f32 + 1.));
            let mat = if j >= 9 { BLUE } else { HOSE };
            m.line(a, b, 3.05, mat);
            m.line(a, a.lerp(b, 0.48), 4.05, mat);
        }
        let nozzle = vec3(side * 26., -14., 12.);
        m.line(path(11.), nozzle, 2.5, BLUE);
        m.line(nozzle, outlet(side), 1.42, BLACK);
    }
    m.casting(vec3(0., 0., 123.), vec3(144., 138., 10.), 3., GRAPHITE);
    m.casting(vec3(0., 0., 131.), vec3(146., 140., 7.), 1.6, STEEL);
    // Rearward extension meets the saddle at Y=317; its low face stays
    // above the swept trunnion even at the bottom of the Z stroke.
    m.casting(vec3(0., 192., 291.), vec3(193., 258., 150.), 6., PLATE);
    m.casting(vec3(0., 311., 291.), vec3(229., 17., 150.), 3., GRAPHITE);
    m.casting(vec3(0., 191., 367.), vec3(192., 243., 6.), 1., INOX);
    m.profile(
        &[
            (-71., 134.),
            (71., 134.),
            (95., 181.),
            (95., 383.),
            (-95., 383.),
            (-95., 181.),
        ],
        2.,
        157.,
        5.,
        IVORY,
    );
    m.casting(vec3(0., 0., 386.), vec3(188., 155., 10.), 3., SLATE);
    m.casting(vec3(0., 11., 410.), vec3(152., 138., 40.), 5., GRAPHITE);
    m.casting(vec3(0., 9., 432.), vec3(140., 130., 7.), 2., STEEL);
    m.profile(
        &[
            (-64., 140.),
            (64., 140.),
            (88., 184.),
            (88., 373.),
            (-88., 373.),
            (-88., 184.),
        ],
        -77.,
        3.5,
        1.,
        PAINT,
    );
    m.panel(vec3(0., -79., 301.), vec3(142., 3., 61.), 8., 1., INOX);
    m.print(vec3(0., -81.1, 308.), 82., 23., [0, 0, 768, 220], INK);
    m.print(vec3(0., -81.1, 287.), 76., 10., [0, 232, 498, 56], INK);
    for s in [-1., 1.] {
        for z in [193., 244., 359.] {
            m.screw(s * 78., -78.7, z, 2.65);
        }
        m.screw(s * 56., -79., 153., 2.8);
        m.at(
            Mat4::from_translation(vec3(s * 94.8, 0., 0.)) * Mat4::from_rotation_z(FRAC_PI_2 * s),
            |m| {
                m.casting(vec3(0., -0.5, 295.), vec3(109., 3., 112.), 1.2, PLATE);
                for i in 0..9 {
                    m.casting(
                        vec3(0., -2.25, 256. + 9.8 * i as f32),
                        vec3(87., 2., 5.4),
                        0.8,
                        RUBBER,
                    );
                }
                for z in [206., 368.] {
                    for x in [-53., 53.] {
                        m.screw(x, 0., z, 3.);
                    }
                }
            },
        );
    }
    crate::cabinet::caution(&mut m, vec3(-38., -79.4, 218.), 57.);
    m.panel(vec3(31., -79.2, 218.), vec3(57., 1.2, 17.), 1., 0.4, INOX);
    m.print(vec3(31., -80., 218.), 48., 8., [0, 294, 498, 55], INK);
    m.panel(vec3(0., -79., 163.), vec3(83., 2., 16.), 5., 0.9, SLATE);
    for i in -7..=7 {
        m.panel(
            vec3(i as f32 * 5., -80., 163.),
            vec3(2.6, 1., 10.),
            1.,
            0.33,
            BLACK,
        );
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trunnion_clears_carriage_and_y_covers_across_full_tilt() {
        let pivot = Vec3::NEG_Z * PIVOT_DEPTH;
        let moving = cradle();
        let platter = table();
        let mut min_z = f32::INFINITY;
        for deg in -90..=90 {
            let rot = Mat4::from_translation(pivot)
                * Mat4::from_rotation_x((deg as f32).to_radians())
                * Mat4::from_translation(-pivot);
            for v in moving.vertices.iter().chain(platter.vertices.iter()) {
                let p = rot.transform_point3(v.pos());
                min_z = min_z.min(p.z);
            }
        }
        let saddle = carriage();
        let deck_top = saddle
            .vertices
            .iter()
            .filter(|v| v.pos().x.abs() < 150.)
            .map(|v| v.pos().z)
            .fold(f32::NEG_INFINITY, f32::max);
        let cover_top = y_cover()
            .vertices
            .iter()
            .map(|v| v.pos().z - 181. - DECK_DROP)
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(
            min_z - deck_top >= 18.,
            "trunnion min_z={min_z:.2} too close to carriage deck_top={deck_top:.2}"
        );
        assert!(
            min_z - cover_top >= 18.,
            "trunnion min_z={min_z:.2} too close to y_cover top={cover_top:.2}"
        );
    }
}
