//! Local tool orientation on a protected ball-centre envelope. Angles are
//! physical A/C coordinates, not Euler interpolation of a displayed mesh.
use crate::ball_cam::BallIndex;
use glam::DVec3;

#[derive(serde::Deserialize, Clone, Copy)]
pub(crate) struct Guide {
    pub lead: f64,
    pub lean: f64,
    pub max_tilt: f64,
    pub scallop: f64,
}

#[derive(Clone, Copy)]
pub(crate) struct Angles {
    pub a: f64,
    pub c: f64,
}
impl Angles {
    pub fn axis(self) -> DVec3 {
        let (sa, ca) = self.a.to_radians().sin_cos();
        let (sc, cc) = self.c.to_radians().sin_cos();
        DVec3::new(sa * sc, sa * cc, ca)
    }
    fn target(self, dir: DVec3, max: f64) -> Self {
        let a = dir.z.clamp(-1., 1.).acos().to_degrees().min(max);
        if a < 0.025 {
            return Self { a: 0., c: self.c };
        }
        let yaw = dir.x.atan2(dir.y).to_degrees();
        let candidate = |tilt: f64, y: f64| Self {
            a: tilt,
            c: self.c + (y - self.c + 180.).rem_euclid(360.) - 180.,
        };
        let pair = [candidate(a, yaw), candidate(-a, yaw + 180.)];
        let cost = |q: Self| (q.a - self.a).abs() + 0.4 * (q.c - self.c).abs();
        if cost(pair[0]) <= cost(pair[1]) {
            pair[0]
        } else {
            pair[1]
        }
    }
}

impl Guide {
    pub fn step(self, r: f64, requested: f64) -> Result<f64, String> {
        if !(-20.0..=20.).contains(&self.lead)
            || !(-20.0..=20.).contains(&self.lean)
            || !(0.0..=35.).contains(&self.max_tilt)
            || !(0.0005..=0.2).contains(&self.scallop)
            || self.scallop >= r
        {
            return Err("前倾与侧倾限 ±20°，摆角限 0–35°，目标残高须为 0.0005–0.2 mm".into());
        }
        let pitch = 2. * (self.scallop * (2. * r - self.scallop)).sqrt();
        Ok(requested.min(pitch))
    }
    pub fn direction(self, normal: DVec3, travel: DVec3) -> DVec3 {
        let along = (travel - normal * normal.dot(travel)).normalize_or_zero();
        let side = along.cross(normal);
        (normal + along * self.lead.to_radians().tan() + side * self.lean.to_radians().tan())
            .normalize()
    }
    // Keep the ball centre invariant. Test the entire approach ray against
    // the target, including clearance halfway between neighbouring poses.
    pub fn follow(
        self,
        index: &BallIndex,
        path: &[(DVec3, DVec3)],
        base: Angles,
        r: f64,
        split_links: bool,
    ) -> Option<Vec<Angles>> {
        let mut out = Vec::with_capacity(path.len());
        let mut prev = base;
        // Tip is linearly interpolated by the controller. Ball-centre chord
        // error <= r*(|da|+|dc|)^2/8. Reserve at least 1 µm of a 2 µm guard.
        let budget = (0.006 / r).sqrt().to_degrees().min(4.);
        let clear =
            |p: DVec3, axis: DVec3| index.contact(p, axis, r + 0.0003).is_none_or(|t| t <= 0.);
        for (i, &(center, dir)) in path.iter().enumerate() {
            let before = if i == 0 { dir } else { path[i - 1].1 };
            let after = path.get(i + 1).map_or(dir, |v| v.1);
            let smooth = (before + dir * 2. + after).normalize_or_zero();
            let aim = prev.target(smooth, self.max_tilt);
            let mut chosen = None;
            for fraction in [1., 0.6, 0.25, 0.] {
                let fallback = if i == 0 { base } else { prev };
                let da = (aim.a - fallback.a) * fraction;
                let dc = (aim.c - fallback.c) * fraction;
                let scale = if i == 0 {
                    1.
                } else {
                    (budget / (da.abs() + dc.abs()).max(1e-9)).min(1.)
                };
                let q = Angles {
                    a: fallback.a + da * scale,
                    c: fallback.c + dc * scale,
                };
                if q.a.abs() > self.max_tilt + 1e-6 || !clear(center, q.axis()) {
                    continue;
                }
                if i > 0 && !split_links {
                    let p0 = path[i - 1].0 - prev.axis() * r;
                    let p1 = center - q.axis() * r;
                    let mid = Angles {
                        a: (prev.a + q.a) * 0.5,
                        c: (prev.c + q.c) * 0.5,
                    }
                    .axis();
                    if !clear((p0 + p1) * 0.5 + mid * r, mid) {
                        continue;
                    }
                }
                chosen = Some(q);
                break;
            }
            // On the vertical raster, Pose::connects independently checks
            // quarter points and breaks unsafe links with a full retract.
            if chosen.is_none() && split_links && clear(center, DVec3::Z) {
                chosen = Some(Angles { a: 0., c: prev.c });
            }
            prev = chosen?;
            out.push(prev);
        }
        Some(out)
    }
}
