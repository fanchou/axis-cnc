//! Exterior of the hinged-belt conveyor and the removable swarf trolley.
//! This models their installation volume, not chip flow or bin capacity.
use crate::mesh::*;
use glam::{vec3, Mat4, Vec3};
use std::f32::consts::TAU;

const OUTLET: f32 = -2116.;
const TRACK: f32 = 315.;

fn trolley(m: &mut Mesh) {
    m.at(
        Mat4::from_translation(vec3(OUTLET, TRACK, crate::machine::GROUND)),
        |m| {
            for side in [-1., 1.] {
                for end in [-1., 1.] {
                    m.at(
                        Mat4::from_translation(vec3(212. * end, 224. * side, 0.)),
                        |m| {
                            m.front(vec3(0., 28., 48.), |m| {
                                m.lathe(0., 56., 0., 48., 48., GASKET, 40);
                                m.lathe(-1., 58., 0., 35., 35., ALLOY, 32);
                                m.lathe(-6., 68., 0., 21., 21., BASALT, 20);
                                m.lathe(-10., 76., 0., 12., 12., STEEL, 6);
                            });
                            for y in [-32., 32.] {
                                m.profile(
                                    &[(-12., 29.), (12., 29.), (49., 102.), (-8., 102.)],
                                    y,
                                    6.,
                                    1.,
                                    SATIN,
                                );
                            }
                            m.at(Mat4::from_translation(vec3(20., 0., 0.)), |m| {
                                m.lathe(97., 26., 0., 44., 44., ANODIZED, 32)
                            });
                        },
                    )
                }
            }
            m.upright(vec3(0., 0., 132.), vec3(539., 539., 32.), 18., 3., BASALT);
            m.upright(vec3(0., 0., 160.), vec3(549., 553., 48.), 13., 4., ANODIZED);
            for side in [-1., 1.] {
                m.profile(
                    &[(-257., 166.), (257., 166.), (320., 554.), (-320., 554.)],
                    side * 272.,
                    14.,
                    3.,
                    BIN,
                );
                for x in [-159., 0., 159.] {
                    m.panel(
                        vec3(x, side * 280., 365.),
                        vec3(19., 13., 313.),
                        8.,
                        3.,
                        BIN,
                    );
                }
                m.at(
                    Mat4::from_translation(vec3(side * 290., 0., 358.))
                        * Mat4::from_rotation_y(side * 0.162),
                    |m| {
                        m.casting(Vec3::ZERO, vec3(14., 535., 398.), 3., BIN);
                    },
                );
                m.front(vec3(0., side * 297., 469.), |m| {
                    m.lathe(-28., 56., 0., 43., 42., BASALT, 44);
                    m.lathe(-37., 74., 0., 24., 24., ALLOY, 32);
                });
                m.casting(
                    vec3(-350., 206. * side, 496.),
                    vec3(93., 32., 37.),
                    4.,
                    ANODIZED,
                );
            }
            m.line(
                vec3(-391., -218., 496.),
                vec3(-391., 218., 496.),
                14.,
                ALLOY,
            );
            m.at(Mat4::from_rotation_x(TAU / 4.), |m| {
                m.formed(
                    vec3(0., 553., 0.),
                    vec3(675., 32., 594.),
                    22.,
                    4.,
                    Some((618., 542., 0., 12.)),
                    ANODIZED,
                );
            });
            m.casting(vec3(0., 0., 187.), vec3(492., 520., 5.), 1.4, SLATE);
        },
    );
}

fn drive(m: &mut Mesh) {
    m.panel(
        vec3(OUTLET, TRACK - 212., 92.),
        vec3(202., 64., 166.),
        26.,
        7.,
        ANODIZED,
    );
    for sx in [-75., 75.] {
        for z in [35., 149.] {
            m.screw(OUTLET + sx, TRACK - 245., z, 6.);
        }
    }
    m.front(vec3(OUTLET, TRACK - 238., 92.), |m| {
        for (y, length, r, mat) in [
            (0., 18., 74., STEEL),
            (18., 55., 64., BASALT),
            (73., 21., 56., ALLOY),
            (94., 155., 50., ANODIZED),
            (249., 66., 59., BASALT),
        ] {
            m.lathe(y, length, 0., r, r, mat, 44);
        }
        for k in 0..20 {
            m.at(Mat4::from_rotation_z(k as f32 * TAU / 20.), |m| {
                m.casting(vec3(0., 53., 172.), vec3(6., 13., 141.), 1.8, BASALT);
            });
        }
        for k in 0..12 {
            m.lathe(
                315.,
                3.,
                k as f32 * 4. + 3.,
                k as f32 * 4. + 5.,
                k as f32 * 4. + 5.,
                GASKET,
                48,
            );
        }
        m.casting(vec3(51., 0., 144.), vec3(57., 79., 107.), 5., ANODIZED);
        m.casting(vec3(82., 0., 144.), vec3(9., 87., 119.), 3., BASALT);
    });
    let wire = |j: f32| {
        let u = j / 30.;
        vec3(
            OUTLET + 78. + u * 262.,
            TRACK - 344. + u * 130. - u * (1. - u) * 223.,
            92. - u * 230. - u * (1. - u) * 265.,
        )
    };
    for k in 0..30 {
        m.line(wire(k as f32), wire(k as f32 + 1.), 8., GASKET);
    }
    m.casting(
        vec3(-1855., TRACK - 193., -139.),
        vec3(42., 62., 33.),
        4.,
        ALLOY,
    );
}

pub fn assembly(m: &mut Mesh) {
    let a = vec3(-1290., TRACK, -657.);
    let b = vec3(-1940., TRACK, 92.);
    let d = b - a;
    m.upright(
        vec3(-1195., TRACK, -667.),
        vec3(427., 451., 210.),
        18.,
        6.,
        ANODIZED,
    );
    m.upright(
        vec3(-1296., TRACK, -786.),
        vec3(205., 420., 34.),
        12.,
        4.,
        BASALT,
    );
    for side in [-1., 1.] {
        m.at(
            Mat4::from_translation(vec3(-1291., TRACK + side * 146., crate::machine::GROUND)),
            |m| {
                m.lathe(0., 15., 0., 42., 42., BLACK, 32);
                m.lathe(15., 69., 0., 16., 16., ALLOY, 20);
                m.lathe(23., 19., 0., 27., 27., ANODIZED, 6);
            },
        );
    }
    m.at(
        Mat4::from_translation((a + b) * 0.5) * Mat4::from_rotation_y(-d.z.atan2(d.x)),
        |m| {
            m.casting(Vec3::ZERO, vec3(d.length() + 76., 399., 223.), 10., BASALT);
            for side in [-1., 1.] {
                m.panel(
                    vec3(0., side * 202., 0.),
                    vec3(d.length() + 14., 18., 215.),
                    28.,
                    4.,
                    ANODIZED,
                );
                m.panel(
                    vec3(0., side * 212., 0.),
                    vec3(d.length() - 131., 6., 109.),
                    17.,
                    2.,
                    BASALT,
                );
                for i in -3..=3 {
                    for z in [-83., 83.] {
                        m.screw(i as f32 * 142., side * 211., z, 4.6);
                    }
                }
            }
            m.casting(
                vec3(11., 0., -111.),
                vec3(d.length() - 12., 385., 14.),
                3.,
                SATIN,
            );
            m.casting(
                vec3(11., 0., 114.),
                vec3(d.length() - 28., 387., 15.),
                3.,
                ANODIZED,
            );
        },
    );
    m.panel(
        vec3(-2056., TRACK, 91.),
        vec3(430., 427., 256.),
        34.,
        8.,
        ANODIZED,
    );
    m.upright(
        vec3(-2056., TRACK, 219.),
        vec3(395., 405., 12.),
        9.,
        3.,
        ALLOY,
    );
    m.upright(
        vec3(OUTLET, TRACK, -58.),
        vec3(260., 366., 71.),
        9.,
        4.,
        BASALT,
    );
    for i in -5..=5 {
        m.casting(
            vec3(OUTLET - 120., TRACK + 29. * i as f32, -138.),
            vec3(9., 27., 118.),
            2.,
            GASKET,
        );
    }
    crate::cabinet::caution(m, vec3(-1960., TRACK - 215., 149.), 87.);
    drive(m);
    trolley(m);
}
