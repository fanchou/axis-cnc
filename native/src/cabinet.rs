//! Split machine enclosure. The fixed enclosure, sliding door and both wash
//! walls have independent draw calls so an inspection view never moves the part.
use crate::mesh::*;
use glam::{vec3, Mat4, Vec3};
use std::f32::consts::{FRAC_PI_2, TAU};

pub const DOOR_STROKE: f32 = 938.;
pub const JAMB: f32 = 431.;
const SILL: f32 = -147.;
const HEADER: f32 = 873.;
const TOP: f32 = 1168.;
const BOTTOM: f32 = -526.;
const FRONT: f32 = -510.;

pub fn warning(m: &mut Mesh, p: Vec3, h: f32) {
    let d = Vec3::X * h * 0.51;
    let top = p + Vec3::Z * h * 0.48;
    let base = p - Vec3::Z * h * 0.42;
    for s in [-1., 1.] {
        m.stripe(base + d * s, top, h * 0.09, BLACK);
    }
    m.stripe(base + d, base - d, h * 0.09, BLACK);
    m.stripe(
        p - Vec3::Z * h * 0.12,
        p + Vec3::Z * h * 0.16,
        h * 0.1,
        BLACK,
    );
    m.block(p - Vec3::Z * h * 0.26, vec3(h * 0.1, 0.6, h * 0.1), BLACK);
}

pub fn caution(m: &mut Mesh, p: Vec3, width: f32) {
    m.at(Mat4::from_translation(p), |m| {
        let h = width * 0.31;
        m.panel(Vec3::ZERO, vec3(width, 1., h), h * 0.06, 0.21, LABEL);
        warning(m, vec3(-width * 0.34, -0.85, 0.), h * 0.78);
        m.print(
            vec3(width * 0.145, -0.85, 0.),
            width * 0.61,
            h * 0.81,
            [521, 228, 300, 121],
            INK,
        );
    });
}

// The apron covers the chip tank. Underneath, the welded skid and the pads
// form the continuous load path from the casting down to the floor.
fn skid(m: &mut Mesh) {
    m.upright(
        vec3(-125., 339., -750.),
        vec3(1920., 1495., 137.),
        56.,
        8.,
        GASKET,
    );
    m.upright(
        vec3(-125., 319., -641.),
        vec3(2022., 1584., 220.),
        76.,
        7.,
        BASALT,
    );
    m.upright(
        vec3(-125., 319., -531.),
        vec3(1998., 1576., 28.),
        64.,
        6.,
        GASKET,
    );
    for x in [-906., -111., 674.] {
        for y in [-313., 919.] {
            m.at(
                Mat4::from_translation(vec3(x, y, crate::machine::GROUND)),
                |m| {
                    m.lathe(0., 20., 0., 68., 66., GASKET, 48);
                    m.lathe(20., 13., 0., 66., 56., ALLOY, 48);
                    m.lathe(33., 40., 0., 21., 21., STEEL, 24);
                    m.lathe(35., 22., 0., 35., 35., BASALT, 6);
                },
            );
        }
    }
    for (x, w) in [(-843., 410.), (-28., 1183.), (684., 219.)] {
        m.panel(vec3(x, -476., -643.), vec3(w, 12., 174.), 9., 2., ANODIZED);
        for s in [-1., 1.] {
            for t in [-1., 1.] {
                m.screw(x + s * (w * 0.5 - 18.), -482., -643. + t * 69., 4.2);
            }
        }
    }
    m.panel(
        vec3(-28., -483., -633.),
        vec3(1132., 8., 120.),
        7.,
        2.,
        BASALT,
    );
    for x in [-478., 425.] {
        m.panel(vec3(x, -487., -616.), vec3(114., 6., 32.), 8., 2., GASKET);
        m.panel(vec3(x, -491., -606.), vec3(101., 3., 8.), 3., 1., ALLOY);
    }
    for j in 0..6 {
        m.panel(
            vec3(-840., -483., -692. + 16. * j as f32),
            vec3(257., 4., 7.),
            3.,
            1.,
            GASKET,
        );
    }
    // Level sight glass and a recessed drain plug on the service end.
    m.panel(
        vec3(684., -483., -642.),
        vec3(46., 6., 122.),
        12.,
        2.,
        GASKET,
    );
    m.panel(vec3(684., -487., -642.), vec3(18., 4., 92.), 7., 1., ALLOY);
    m.panel(vec3(684., -490., -659.), vec3(12., 2., 50.), 5., 0.5, HOSE);
}

fn side_service(m: &mut Mesh, side: f32) {
    let x = if side < 0. { -1160. } else { 910. };
    m.at(
        Mat4::from_translation(vec3(x, 0., 0.)) * Mat4::from_rotation_z(side * FRAC_PI_2),
        |m| {
            for (y, w) in [(156., 828.), (834., 515.)] {
                let x = side * y;
                m.panel(vec3(x, 0., 320.), vec3(w, 3., 1657.), 8., 1., GASKET);
                m.panel(
                    vec3(x, -3., 320.),
                    vec3(w - 7., 5., 1651.),
                    6.,
                    2.,
                    if y > 700. { SATIN } else { CERAMIC },
                );
                for z in [-233., 897.] {
                    m.panel(
                        vec3(x + side * (w * 0.5 - 20.), -7., z),
                        vec3(21., 12., 88.),
                        4.,
                        2.,
                        ALLOY,
                    );
                }
                let grip = x - side * (w * 0.5 - 78.);
                m.panel(vec3(grip, -6.5, 277.), vec3(41., 7., 215.), 16., 2., GASKET);
                m.panel(
                    vec3(grip, -11., 277.),
                    vec3(21., 13., 189.),
                    9.,
                    3.,
                    ANODIZED,
                );
                m.screw(grip, -18., 204., 5.);
                if y < 700. {
                    for k in 0..9 {
                        let z = -354. + 17. * k as f32;
                        for dx in [-128., 128.] {
                            m.panel(vec3(x + dx, -6., z), vec3(230., 3., 8.), 3., 1., BASALT);
                            m.panel(
                                vec3(x + dx, -8., z + 3.),
                                vec3(230., 4., 3.),
                                1.4,
                                0.6,
                                CERAMIC,
                            );
                        }
                    }
                } else {
                    for z in [-202., 813.] {
                        m.panel(vec3(x, -6., z), vec3(358., 13., 294.), 12., 3., ANODIZED);
                        for k in -7..=7 {
                            m.casting(
                                vec3(x, -14., z + 17. * k as f32),
                                vec3(323., 7., 12.),
                                2.,
                                BASALT,
                            );
                        }
                    }
                }
            }
        },
    );
}

fn roof(m: &mut Mesh) {
    m.upright(
        vec3(-125., 318., 1152.),
        vec3(1985., 1578., 64.),
        76.,
        7.,
        ANODIZED,
    );
    m.upright(
        vec3(-125., 350., 1197.),
        vec3(1914., 1416., 33.),
        57.,
        5.,
        BASALT,
    );
    // Telescopic roof cover along the moving X saddle and the fixed air plenum.
    for i in 0..11 {
        m.casting(
            vec3((i - 5) as f32 * 84., -12., 1218.),
            vec3(81., 561., 14.),
            2.,
            SATIN,
        );
    }
    m.upright(
        vec3(-67., 655., 1243.),
        vec3(1185., 582., 76.),
        36.,
        8.,
        ANODIZED,
    );
    m.upright(
        vec3(-67., 655., 1282.),
        vec3(1158., 568., 9.),
        32.,
        3.,
        SATIN,
    );
    for x in [-342., 214.] {
        m.at(Mat4::from_translation(vec3(x, 651., 1286.)), |m| {
            m.lathe(0., 11., 0., 192., 192., BASALT, 72);
            for k in 0..16 {
                let r = 24. + 10.2 * k as f32;
                m.lathe(11., 4., r - 3., r, r, ANODIZED, 64);
            }
            for k in 0..6 {
                m.at(Mat4::from_rotation_z(TAU * k as f32 / 6.), |m| {
                    m.casting(vec3(93., 0., 14.), vec3(184., 9., 4.), 1., ALLOY);
                });
            }
        });
    }
    // A slim continuous light column, carried by the right shoulder.
    m.at(Mat4::from_translation(vec3(736., -113., 1180.)), |m| {
        m.lathe(0., 19., 0., 46., 34., BASALT, 48);
        m.lathe(19., 84., 0., 14., 14., ALLOY, 32);
        m.lathe(103., 31., 0., 28., 28., GASKET, 48);
        for (j, tone) in [RUN, READY, FAULT].into_iter().enumerate() {
            m.lathe(134. + j as f32 * 38., 35., 0., 28., 28., tone, 48);
            m.lathe(169. + j as f32 * 38., 3., 0., 28., 28., ANODIZED, 48);
        }
        m.lathe(248., 6., 0., 28., 24., GASKET, 48);
    });
}

fn shell(m: &mut Mesh) {
    let height = TOP - BOTTOM;
    let mid = (TOP + BOTTOM) * 0.5;
    // Two asymmetrical bays. The curved front returns are structural surfaces,
    // not interrupted by the side service panels.
    for (x, w, side) in [(-816., 688., -1.), (691., 438., 1.)] {
        m.upright(
            vec3(x, 322., mid),
            vec3(w, 1664., height),
            116.,
            8.,
            CERAMIC,
        );
        m.panel(
            vec3((JAMB + 46.) * side, -454., mid),
            vec3(92., 103., height - 15.),
            12.,
            5.,
            BASALT,
        );
        side_service(m, side);
        let q = side * 507.;
        m.panel(
            vec3(q, FRONT, mid),
            vec3(40., 16., height - 6.),
            7.,
            2.,
            ALLOY,
        );
        m.panel(
            vec3(q, -519., mid),
            vec3(18., 4., height - 10.),
            5.,
            1.,
            GASKET,
        );
    }
    m.upright(
        vec3(0., 819., mid),
        vec3(1243., 666., height),
        14.,
        5.,
        SATIN,
    );
    m.panel(
        vec3(0., -13., (TOP + HEADER) * 0.5),
        vec3(1022., 958., TOP - HEADER),
        9.,
        3.,
        BASALT,
    );
    m.panel(
        vec3(0., -450., (BOTTOM + SILL) * 0.5),
        vec3(1022., 112., SILL - BOTTOM),
        9.,
        3.,
        ANODIZED,
    );
    m.panel(
        vec3(0., -42., -347.),
        vec3(1016., 901., 275.),
        12.,
        4.,
        BASALT,
    );
    // The jamb blocks and stainless loading lip meet the fixed tray. The
    // door runs ahead of the jamb on two rails and can clear the full opening.
    for s in [-1., 1.] {
        m.panel(
            vec3(s * 444., -459., 363.),
            vec3(26., 92., 1025.),
            6.,
            2.,
            ALLOY,
        );
        m.panel(
            vec3(s * 440., -507., 363.),
            vec3(16., 11., 1040.),
            5.,
            2.,
            GASKET,
        );
    }
    m.upright(
        vec3(0., -451., SILL - 12.),
        vec3(864., 122., 24.),
        5.,
        3.,
        ALLOY,
    );
    m.panel(vec3(0., -509., -316.), vec3(852., 9., 225.), 7., 2., BASALT);
    for z in [-497., 1144.] {
        m.panel(
            vec3(-285., -527., z),
            vec3(1560., 40., 42.),
            9.,
            4.,
            ANODIZED,
        );
        m.panel(vec3(-285., -548., z), vec3(1553., 5., 10.), 4., 1., ALLOY);
    }
    // Satin aluminum type, small process plate and a vertical light pipe.
    m.print(vec3(-807., -511.6, 929.), 396., 119., [0, 0, 768, 220], INK);
    m.print(
        vec3(-807., -511.7, 857.),
        331.,
        34.,
        [1416, 154, 620, 66],
        INK,
    );
    m.panel(
        vec3(-567., -511., 334.),
        vec3(27., 6., 1516.),
        11.,
        2.,
        BASALT,
    );
    m.panel(
        vec3(-567., -515., 694.),
        vec3(10., 4., 765.),
        4.,
        1.,
        STATUS,
    );
    m.panel(
        vec3(-789., -511., -355.),
        vec3(262., 6., 73.),
        4.,
        1.5,
        ALLOY,
    );
    m.print(
        vec3(-789., -515., -355.),
        233.,
        46.,
        [1040, 860, 990, 148],
        INK,
    );
    for s in [-1., 1.] {
        m.screw(-789. + s * 121., -514., -355., 2.7);
    }
    // Separate maintenance doors on the electrical cabinet, including a
    // three-phase isolator, hinges, latches and filtered ventilation.
    m.at(
        Mat4::from_translation(vec3(-98., 1152., 314.)) * Mat4::from_rotation_z(TAU / 2.),
        |m| {
            m.panel(Vec3::ZERO, vec3(1816., 68., 1583.), 25., 6., BASALT);
            for j in -1..=1 {
                let x = j as f32 * 602.;
                m.panel(vec3(x, -34., 0.), vec3(596., 19., 1568.), 5., 2., CERAMIC);
                m.panel(
                    vec3(x - 224., -44., 0.),
                    vec3(39., 13., 220.),
                    12.,
                    5.,
                    ANODIZED,
                );
                for z in [-620., 0., 620.] {
                    m.panel(vec3(x + 279., -42., z), vec3(28., 23., 96.), 6., 3., SATIN);
                }
            }
            m.front(vec3(607., -44., 320.), |m| {
                m.lathe(0., 14., 0., 57., 57., LABEL, 48);
                m.lathe(14., 12., 0., 42., 42., CRIMSON, 40);
                m.casting(vec3(0., 0., 39.), vec3(24., 81., 33.), 4., CRIMSON);
            });
            for i in 0..14 {
                m.casting(
                    vec3(-601., -45., -655. + i as f32 * 17.),
                    vec3(364., 6., 8.),
                    2.,
                    BASALT,
                );
            }
        },
    );
    roof(m);
}
pub fn exterior() -> Mesh {
    let mut m = Mesh::default();
    // The cyclorama closes the floor at shallow elevation without a horizon seam.
    m.lathe(
        crate::machine::GROUND - 10.,
        23200.,
        19800.,
        19810.,
        19810.,
        FLOOR,
        96,
    );
    skid(&mut m);
    shell(&mut m);
    crate::pendant::assembly(&mut m);
    crate::conveyor::assembly(&mut m);
    m
}

pub fn door() -> Mesh {
    let mut m = Mesh::default();
    // The concentric rebates capture the edge of the safety glazing.
    let mut rim = |y, z, w, d, h, r, b, iw, ih, ir, mat| {
        m.formed(
            vec3(0., y, z),
            vec3(w, d, h),
            r,
            b,
            Some((iw, ih, 346. - z, ir)),
            mat,
        );
    };
    rim(
        -555., 321., 1000., 55., 1586., 47., 7., 805., 913., 60., ANODIZED,
    );
    rim(
        -585., 321., 995., 12., 1582., 43., 4., 806., 914., 61., ALLOY,
    );
    rim(
        -594., 321., 982., 11., 1568., 40., 3., 806., 914., 61., LACQUER,
    );
    rim(
        -579., 346., 816., 34., 924., 66., 2., 794., 902., 54., GASKET,
    );
    rim(
        -578., 346., 798., 15., 906., 56., 1.4, 785., 893., 49.5, ALLOY,
    );
    rim(
        -572., 346., 787., 10., 895., 50., 1.3, 776., 884., 45., GASKET,
    );
    m.print(
        vec3(-249., -600.8, 950.),
        334.,
        106.,
        [768, 0, 640, 220],
        LETTERS,
    );
    m.print(
        vec3(308., -600.8, 949.),
        177.,
        45.,
        [1416, 0, 620, 154],
        ETCHED,
    );
    m.panel(
        vec3(-8., -600., -330.),
        vec3(834., 3., 5.),
        2.,
        0.8,
        ANODIZED,
    );
    m.panel(vec3(-8., -600., -337.), vec3(834., 3., 3.), 1., 0.7, GASKET);
    // Offset, machined pull handle on two saddles. Its bosses stay outside
    // the viewing area at all slide positions.
    for z in [-74., 759.] {
        m.panel(vec3(448., -614., z), vec3(59., 40., 76.), 16., 6., BASALT);
        m.upright(vec3(448., -648., z), vec3(38., 101., 56.), 14., 6., ALLOY);
        m.screw(448., -699., z, 6.);
    }
    m.at(Mat4::from_translation(vec3(448., -681., -53.)), |m| {
        m.lathe(0., 795., 0., 18., 18., ALLOY, 44);
        m.lathe(118., 552., 0., 19., 19., ANODIZED, 44);
        for z in [107., 670.] {
            m.lathe(z, 11., 0., 19., 19., GASKET, 36);
        }
    });
    for x in [-56., 331.] {
        for z in [-478., 1127.] {
            m.panel(vec3(x, -554., z), vec3(124., 32., 48.), 8., 2., BASALT);
        }
    }
    m.print(vec3(0., -574., 346.), 778., 886., [0, 0, 2048, 1024], GLASS);
    m
}

/// Formed stainless inner liner, light coves, sealed ATC hatch and flushing rail.
pub fn wall(side: f32) -> Mesh {
    let mut m = Mesh::default();
    m.at(
        Mat4::from_translation(Vec3::X * side * 479.) * Mat4::from_rotation_z(-side * FRAC_PI_2),
        |m| {
            m.casting(vec3(0., 14., 346.), vec3(866., 65., 1080.), 5., BASALT);
            for (x, w) in [(-344., 167.), (0., 515.), (344., 167.)] {
                m.panel(vec3(x, -19., 351.), vec3(w, 8., 1058.), 5., 2., SATIN);
                for z in [-121., 319., 810.] {
                    for dx in [-1., 1.] {
                        m.screw(x + dx * (w * 0.5 - 13.), -23., z, 2.9);
                    }
                }
            }
            for s in [-1., 1.] {
                let x = s * 340.;
                m.panel(vec3(x, -24., 301.), vec3(68., 19., 688.), 13., 5., BASALT);
                m.panel(vec3(x, -34., 301.), vec3(59., 9., 677.), 10., 3., ALLOY);
                m.panel(vec3(x, -39., 301.), vec3(47., 5., 659.), 8., 2., LIGHT);
                for z in [-20., 622.] {
                    m.panel(vec3(x, -42., z), vec3(51., 4., 26.), 4., 1., ANODIZED);
                }
            }
            if side < 0. {
                m.panel(
                    vec3(0., -24., 267.),
                    vec3(423., 18., 352.),
                    15.,
                    4.,
                    ANODIZED,
                );
                m.panel(vec3(0., -35., 267.), vec3(409., 10., 336.), 11., 3., GASKET);
                m.panel(vec3(0., -42., 267.), vec3(401., 9., 329.), 9., 2., INOX);
                m.panel(vec3(0., -48., 108.), vec3(399., 13., 13.), 4., 1., ALLOY);
                caution(m, vec3(0., -47., 379.), 97.);
            } else {
                m.panel(vec3(0., -23., 179.), vec3(395., 12., 472.), 8., 2., INOX);
                for j in -4..=4 {
                    m.panel(
                        vec3(j as f32 * 42., -29., 179.),
                        vec3(5., 6., 437.),
                        2.,
                        1.,
                        ALLOY,
                    );
                }
            }
            m.panel(vec3(0., -33., -42.), vec3(556., 36., 31.), 6., 3., ALLOY);
            for j in -4..=4 {
                m.front(vec3(59. * j as f32, -51., -42.), |m| {
                    m.lathe(0., 6., 0., 7., 7., GOLD, 6);
                    m.lathe(6., 4., 0., 5., 3., BASALT, 12);
                });
            }
            // The top closes the chamber when looking up through the door.
            m.casting(vec3(0., -248., 862.), vec3(852., 467., 20.), 2., PAINT);
            m.casting(vec3(-4., -174., 848.), vec3(714., 82., 9.), 2., LIGHT);
        },
    );
    m
}
