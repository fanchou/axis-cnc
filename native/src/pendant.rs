//! Height-adjustable pendant on a two-pivot roof arm. Coordinates of the
//! keyboard are local to the inclined lower housing, not projected on the door.
use crate::mesh::*;
use glam::{vec3, Mat4, Vec3};
use std::f32::consts::TAU;

fn joint(m: &mut Mesh, x: f32, y: f32, z: f32) {
    m.at(Mat4::from_translation(vec3(x, y, z)), |m| {
        for (dz, h, r, mat) in [
            (-70., 22., 58., BASALT),
            (-48., 10., 61., ALLOY),
            (-38., 83., 59., CERAMIC),
            (45., 6., 55., GASKET),
            (51., 12., 53., ALLOY),
            (63., 4., 46., BASALT),
        ] {
            m.lathe(dz, h, 0., r, r, mat, 48);
        }
    });
}
fn encoder(m: &mut Mesh, x: f32, label: u32) {
    m.print(
        vec3(x, -5.5, 32.),
        53.,
        11.,
        [1704, label, 320, 62],
        LETTERS,
    );
    m.front(vec3(x, -5., -4.), |m| {
        m.lathe(0., 2., 0., 27., 27., GASKET, 48);
        m.lathe(2., 1., 0., 25., 25., ANODIZED, 48);
        for k in -12i32..=12 {
            m.at(Mat4::from_rotation_z(k as f32 * 0.207), |m| {
                m.block(
                    vec3(0., -22., 3.4),
                    vec3(1.2, if k % 4 == 0 { 5. } else { 2.7 }, 0.7),
                    IVORY,
                );
            });
        }
        m.lathe(3., 7., 0., 19., 18., ALLOY, 48);
        m.lathe(10., 19., 0., 17., 16., RUBBER, 32);
        for k in 0..18 {
            m.at(Mat4::from_rotation_z(k as f32 * TAU / 18.), |m| {
                m.casting(vec3(0., 16., 19.), vec3(3., 3., 19.), 1., BASALT);
            });
        }
        m.lathe(29., 2., 0., 15., 14., ANODIZED, 40);
        m.block(vec3(3., -10., 31.), vec3(3., 10., 1.), IVORY);
    })
}
fn controls(m: &mut Mesh) {
    m.panel(vec3(0., 26., 7.), vec3(528., 70., 112.), 16., 8., ALLOY);
    m.panel(vec3(0., -9., 7.), vec3(513., 8., 96.), 11., 3., GASKET);
    m.at(Mat4::from_translation(vec3(0., -8.6, 0.)), |m| {
        for i in 0..8 {
            let x = -224. + (i % 4) as f32 * 37.;
            let z = if i < 4 { 25. } else { -11. };
            m.panel(
                vec3(x, -6., z),
                vec3(33., 5., 31.),
                3.,
                1.,
                if i == 2 { TEAL } else { ANODIZED },
            );
            m.print(
                vec3(x, -9.1, z),
                29.,
                12.,
                [1040 + i % 5 * 200, 680 + i / 5 * 84, 200, 84],
                LETTERS,
            );
        }
        for (x, mat, k) in [(-64., TEAL, 0), (-18., CRIMSON, 1)] {
            m.front(vec3(x, -5., -1.), |m| {
                m.lathe(0., 3., 0., 19., 19., ALLOY, 36);
                m.lathe(3., 5., 0., 17., 16., GASKET, 36);
                m.lathe(8., 4., 0., 14., 14., mat, 36);
            });
            m.print(
                vec3(x, -5.2, 28.),
                42.,
                16.,
                [1640 + 200 * k, 764, 200, 84],
                LETTERS,
            );
        }
        encoder(m, 49., 290);
        encoder(m, 123., 226);
        m.front(vec3(206., -5., 7.), |m| {
            m.lathe(0., 4., 0., 43., 43., LABEL, 64);
            m.lathe(4., 12., 0., 22., 20., RUBBER, 40);
            m.lathe(16., 11., 0., 18., 23., CRIMSON, 48);
            m.lathe(27., 13., 0., 29., 28., CRIMSON, 48);
            m.lathe(40., 4., 0., 28., 23., CRIMSON, 48);
        });
        m.print(vec3(206., -10., 40.), 38., 8., [1364, 230, 326, 63], INK);
    });
}
fn keyboard(m: &mut Mesh) {
    m.panel(vec3(0., 28., 0.), vec3(526., 80., 169.), 15., 9., BASALT);
    m.panel(vec3(0., -11., 0.), vec3(512., 9., 151.), 10., 3., ANODIZED);
    for j in 0..4 {
        for i in 0..13 {
            let x = -227. + (i * 25) as f32 + if i >= 10 { 14. } else { 0. };
            let z = 40. - (j * 26) as f32;
            m.casting(
                vec3(x, -18., z),
                vec3(22.8, 7., 22.8),
                2.2,
                if i >= 10 { SATIN } else { BASALT },
            );
            m.print(
                vec3(x, -22., z),
                18.,
                18.,
                [1040 + i * 76, 370 + j * 76, 76, 76],
                LETTERS,
            );
        }
    }
    for x in -1i32..=1 {
        for z in -1i32..=1 {
            if x.abs() + z.abs() > 1 {
                continue;
            }
            m.casting(
                vec3(155. + 24. * x as f32, -18., z as f32 * 25.),
                vec3(22., 7., 22.),
                2.,
                if x + z == 0 { TEAL } else { PLATE },
            );
        }
    }
    for j in -2..=2 {
        m.casting(
            vec3(222., -18., j as f32 * 24.),
            vec3(29., 7., 20.),
            2.,
            PLATE,
        );
        m.block(vec3(222., -22., j as f32 * 24.), vec3(9., 0.6, 2.), IVORY);
    }
    m.at(Mat4::from_translation(vec3(0., -1., -134.)), controls);
}
pub fn assembly(m: &mut Mesh) {
    // Bearing bracket extends into the right jamb. The box section between
    // the swivels carries both the monitor and the hand-rest through the post.
    m.upright(
        vec3(764., -408., 1052.),
        vec3(164., 332., 166.),
        24.,
        8.,
        BASALT,
    );
    m.upright(
        vec3(764., -493., 1085.),
        vec3(96., 210., 88.),
        14.,
        3.,
        ALLOY,
    );
    joint(m, 764., -596., 1084.);
    let a = vec3(764., -596., 1084.);
    let b = vec3(1060., -802., 1084.);
    let delta = b - a;
    m.at(
        Mat4::from_translation((a + b) * 0.5) * Mat4::from_rotation_z(delta.y.atan2(delta.x)),
        |m| {
            m.upright(
                Vec3::ZERO,
                vec3(delta.length() - 72., 79., 84.),
                12.,
                6.,
                ALLOY,
            );
            m.upright(
                Vec3::Z * 42.,
                vec3(delta.length() - 69., 59., 5.),
                6.,
                1.,
                BASALT,
            );
        },
    );
    joint(m, b.x, b.y, b.z);
    m.at(
        Mat4::from_translation(vec3(b.x, b.y, 0.)) * Mat4::from_rotation_z(-0.29),
        |m| {
            m.upright(vec3(0., 0., 814.), vec3(84., 78., 410.), 12., 4., ALLOY);
            m.upright(vec3(0., 0., 949.), vec3(87., 81., 94.), 13., 3., BASALT);
            m.upright(vec3(0., 0., 742.), vec3(105., 98., 40.), 12., 5., BASALT);
            m.panel(
                vec3(0., -4., 566.),
                vec3(192., 129., 319.),
                21.,
                14.,
                BASALT,
            );
            m.panel(vec3(0., -84., 563.), vec3(531., 98., 406.), 25., 12., ALLOY);
            m.panel(
                vec3(0., -125., 563.),
                vec3(538., 43., 409.),
                25.,
                8.,
                BASALT,
            );
            m.panel(
                vec3(0., -145., 563.),
                vec3(530., 8., 401.),
                23.,
                2.6,
                LACQUER,
            );
            m.print(vec3(0., -149.7, 571.), 467., 292., [0, 0, 2048, 1024], LCD);
            m.print(
                vec3(-181., -149.8, 736.),
                111.,
                24.,
                [836, 226, 528, 122],
                LETTERS,
            );
            m.panel(
                vec3(223., -149.7, 734.),
                vec3(24., 2., 4.),
                1.9,
                0.7,
                STATUS,
            );
            for i in 0..10 {
                m.panel(
                    vec3(-207. + 46. * i as f32, -151., 398.),
                    vec3(42., 7., 18.),
                    3.,
                    1.4,
                    ANODIZED,
                );
            }
            m.panel(
                vec3(0., -71., 320.),
                vec3(509., 140., 152.),
                18.,
                5.,
                BASALT,
            );
            m.at(
                Mat4::from_translation(vec3(0., -181., 301.)) * Mat4::from_rotation_x(-0.6),
                keyboard,
            );
            // Tubular guard with a cross bar, continuous into the two bosses.
            for side in [-1., 1.] {
                let x = side * 259.;
                m.panel(vec3(x, -112., 315.), vec3(51., 108., 60.), 11., 6., ALLOY);
                let a = vec3(x, -155., 315.);
                let b = vec3(side * 280., -321., 152.);
                m.line(a, b, 13., ANODIZED);
                m.line(b, b - Vec3::X * side * 52., 13., ANODIZED);
            }
            m.line(
                vec3(-235., -321., 152.),
                vec3(235., -321., 152.),
                13.,
                ALLOY,
            );
        },
    );
}
