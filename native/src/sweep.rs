//! Intersection of a vertical dexel with a continuously translated cutter.
//! At a fixed orientation the cylinder sweep is convex. Its boundary is the
//! two end poses, the swept caps, and the tangency envelope of the side.
use crate::program::{Motion, Nose, Point, Setup, Tool};
use glam::{DVec3, Vec2, Vec3};

fn minimize(mut a: f64, mut b: f64, f: &impl Fn(f64) -> f64) -> f64 {
    const INV_PHI: f64 = 0.618_033_988_749_894_9;
    let mut x1 = b - INV_PHI * (b - a);
    let mut x2 = a + INV_PHI * (b - a);
    let mut f1 = f(x1);
    let mut f2 = f(x2);
    for _ in 0..24 {
        if f1 < f2 {
            b = x2;
            x2 = x1;
            f2 = f1;
            x1 = b - INV_PHI * (b - a);
            f1 = f(x1);
        } else {
            a = x1;
            x1 = x2;
            f1 = f2;
            x2 = a + INV_PHI * (b - a);
            f2 = f(x2);
        }
    }
    (a + b) * 0.5
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub lo: f32,
    pub hi: f32,
}
impl Span {
    pub fn new(lo: f32, hi: f32) -> Self {
        Self { lo, hi }
    }
    pub fn length(self) -> f32 {
        (self.hi - self.lo).max(0.)
    }
    pub fn overlap(self, b: Self) -> f32 {
        self.hi.min(b.hi) - self.lo.max(b.lo)
    }
    fn extend(&mut self, other: Self) {
        self.lo = self.lo.min(other.lo);
        self.hi = self.hi.max(other.hi)
    }
}

#[derive(Clone, Copy)]
struct ObliqueCand {
    inv_m: f64,
    inv_hm: f64,
    d: DVec3,
    inv_a: f64,
    bx: f64,
    by: f64,
    b0: f64,
}

impl ObliqueCand {
    const ZERO: Self = Self {
        inv_m: 0.,
        inv_hm: 0.,
        d: DVec3::ZERO,
        inv_a: 0.,
        bx: 0.,
        by: 0.,
        b0: 0.,
    };
    fn new(
        (m, bx, by, b0): (f64, f64, f64, f64),
        n: DVec3,
        axial: f64,
        pv: DVec3,
        ez: DVec3,
    ) -> Self {
        let hm = n.z - m * axial;
        let d = ez - m * pv;
        let a = d.length_squared();
        Self {
            inv_m: if m.abs() < 1e-12 { 0. } else { 1. / m },
            inv_hm: if hm.abs() < 1e-12 { 0. } else { 1. / hm },
            d,
            inv_a: if a < 1e-18 { 0. } else { 1. / a },
            bx,
            by,
            b0,
        }
    }
}

#[derive(Clone, Copy)]
struct PreparedOblique {
    start_xy: Vec2,
    start_z: f32,
    r2: f64,
    len: f64,
    n: DVec3,
    axial: f64,
    pv: DVec3,
    v: DVec3,
    cyl: [ObliqueCand; 5],
    cyl_len: u8,
    sph: [ObliqueCand; 3],
    sph_len: u8,
}

impl PreparedOblique {
    fn build(s: &Sweep) -> Self {
        let n = s.axis.as_dvec3().normalize();
        let v = s.delta.as_dvec3();
        let axial = n.dot(v);
        let pv = v - n * axial;
        let ez = DVec3::Z - n * n.z;
        let pv2 = pv.length_squared();
        let len = s.len as f64;
        let moving = s.delta != Vec3::ZERO;

        let mut cyl = [ObliqueCand::ZERO; 5];
        let mut cyl_len = 0usize;
        cyl[cyl_len] = ObliqueCand::new((0., 0., 0., 0.), n, axial, pv, ez);
        cyl_len += 1;
        if moving {
            cyl[cyl_len] = ObliqueCand::new((0., 0., 0., 1.), n, axial, pv, ez);
            cyl_len += 1;
            if pv2 > 1e-15 {
                let inv_pv2 = 1. / pv2;
                cyl[cyl_len] = ObliqueCand::new(
                    (ez.dot(pv) * inv_pv2, pv.x * inv_pv2, pv.y * inv_pv2, 0.),
                    n,
                    axial,
                    pv,
                    ez,
                );
                cyl_len += 1;
            }
            if axial.abs() > 1e-12 {
                let inv_ax = 1. / axial;
                let m = n.z * inv_ax;
                cyl[cyl_len] =
                    ObliqueCand::new((m, n.x * inv_ax, n.y * inv_ax, 0.), n, axial, pv, ez);
                cyl_len += 1;
                cyl[cyl_len] = ObliqueCand::new(
                    (m, n.x * inv_ax, n.y * inv_ax, -len * inv_ax),
                    n,
                    axial,
                    pv,
                    ez,
                );
                cyl_len += 1;
            }
        }

        let mut sph = [ObliqueCand::ZERO; 3];
        let mut sph_len = 0usize;
        if s.ball {
            let vv = v.length_squared();
            sph[sph_len] = ObliqueCand::new((0., 0., 0., 0.), DVec3::ZERO, 0., v, DVec3::Z);
            sph_len += 1;
            if moving {
                sph[sph_len] = ObliqueCand::new((0., 0., 0., 1.), DVec3::ZERO, 0., v, DVec3::Z);
                sph_len += 1;
                if vv > 1e-15 {
                    let inv_vv = 1. / vv;
                    sph[sph_len] = ObliqueCand::new(
                        (v.z * inv_vv, v.x * inv_vv, v.y * inv_vv, 0.),
                        DVec3::ZERO,
                        0.,
                        v,
                        DVec3::Z,
                    );
                    sph_len += 1;
                }
            }
        }

        Self {
            start_xy: s.start.truncate(),
            start_z: s.start.z,
            r2: (s.r as f64).powi(2),
            len,
            n,
            axial,
            pv,
            v,
            cyl,
            cyl_len: cyl_len as u8,
            sph,
            sph_len: sph_len as u8,
        }
    }

    #[inline]
    fn intersect(&self, xy: Vec2) -> Option<Span> {
        let qx = (xy.x - self.start_xy.x) as f64;
        let qy = (xy.y - self.start_xy.y) as f64;
        let offset = self.n.x * qx + self.n.y * qy;
        let pp = DVec3::new(
            qx - self.n.x * offset,
            qy - self.n.y * offset,
            -self.n.z * offset,
        );
        let mut lo_out = f32::INFINITY;
        let mut hi_out = f32::NEG_INFINITY;
        let r2 = self.r2;
        let len = self.len;
        let start_z = self.start_z;

        for c in &self.cyl[..self.cyl_len as usize] {
            let b = c.bx * qx + c.by * qy + c.b0;
            let mut lo = -100000.0_f64;
            let mut hi = 100000.0_f64;
            if c.inv_m == 0. {
                if !(-1e-8..=1. + 1e-8).contains(&b) {
                    continue;
                }
            } else {
                let u = -b * c.inv_m;
                let w = (1. - b) * c.inv_m;
                lo = lo.max(u.min(w));
                hi = hi.min(u.max(w));
                if lo > hi + 1e-8 {
                    continue;
                }
            }
            let h0 = offset - b * self.axial;
            if c.inv_hm == 0. {
                if h0 < -1e-8 || h0 > len + 1e-8 {
                    continue;
                }
            } else {
                let u = -h0 * c.inv_hm;
                let w = (len - h0) * c.inv_hm;
                lo = lo.max(u.min(w));
                hi = hi.min(u.max(w));
                if lo > hi + 1e-8 {
                    continue;
                }
            }
            let o = pp - b * self.pv;
            if c.inv_a == 0. {
                if o.length_squared() > r2 {
                    continue;
                }
            } else {
                let mid = -c.d.dot(o) * c.inv_a;
                let h2 = (r2 - (o + mid * c.d).length_squared()) * c.inv_a;
                if h2 < 0. {
                    continue;
                }
                let h = h2.sqrt();
                lo = lo.max(mid - h);
                hi = hi.min(mid + h);
            }
            if hi >= lo {
                lo_out = lo_out.min(lo as f32 + start_z);
                hi_out = hi_out.max(hi as f32 + start_z);
            }
        }

        if self.sph_len > 0 {
            let p = DVec3::new(qx, qy, 0.);
            for c in &self.sph[..self.sph_len as usize] {
                let b = c.bx * qx + c.by * qy + c.b0;
                let mut lo = -100000.0_f64;
                let mut hi = 100000.0_f64;
                if c.inv_m == 0. {
                    if !(-1e-8..=1. + 1e-8).contains(&b) {
                        continue;
                    }
                } else {
                    let u = -b * c.inv_m;
                    let w = (1. - b) * c.inv_m;
                    lo = lo.max(u.min(w));
                    hi = hi.min(u.max(w));
                    if lo > hi + 1e-8 {
                        continue;
                    }
                }
                let o = p - b * self.v;
                if c.inv_a == 0. {
                    if o.length_squared() > r2 {
                        continue;
                    }
                } else {
                    let mid = -c.d.dot(o) * c.inv_a;
                    let h2 = (r2 - (o + mid * c.d).length_squared()) * c.inv_a;
                    if h2 < 0. {
                        continue;
                    }
                    let h = h2.sqrt();
                    lo = lo.max(mid - h);
                    hi = hi.min(mid + h);
                }
                if hi >= lo {
                    lo_out = lo_out.min(lo as f32 + start_z);
                    hi_out = hi_out.max(hi as f32 + start_z);
                }
            }
        }

        (hi_out >= lo_out).then_some(Span::new(lo_out, hi_out))
    }
}

#[derive(Clone, Copy)]
struct PreparedConic {
    start_xy: Vec2,
    start_z: f32,
    max_r: f64,
    len: f64,
    n: DVec3,
    v: DVec3,
    axial: f64,
    inv_axial: f64,
    pv: DVec3,
    ez: DVec3,
    ez2: f64,
    ez_dot_pv: f64,
    pv2: f64,
    inv_vv: f64,
    k: f64,
    h_lo: f64,
    h_cap: f64,
    r_base: f64,
    has_ball: bool,
    r_tip2: f64,
    shift: DVec3,
    sph_m: f64,
    sph_d: DVec3,
    sph_inv_a: f64,
    cone_denom: f64,
    cone_inv_denom: f64,
    cone_ka: f64,
    cone_m: f64,
    cyl_inv_pv2: f64,
    cyl_m: f64,
    moving: bool,
}

impl PreparedConic {
    fn build(s: &Sweep, nose: Nose) -> Self {
        let n = s.axis.as_dvec3().normalize();
        let v = s.delta.as_dvec3();
        let max_r = s.r as f64;
        let len = s.len as f64;
        let k = if nose.taper > 0. {
            nose.taper
        } else {
            1. / nose.slope
        };
        let (h_lo, h_cap, r_base) = if nose.taper > 0. {
            if nose.ball {
                let r = nose.radius;
                let hyp = (1. + k * k).sqrt();
                let rt = r / hyp;
                let zt = r * (1. - k / hyp);
                let h_cap = (zt + (max_r - rt).max(0.) / k).min(len);
                (zt, h_cap, rt - k * zt)
            } else {
                let h_cap = ((max_r - nose.flat).max(0.) / k).min(len);
                (0., h_cap, nose.flat)
            }
        } else {
            let h_cap = ((max_r - nose.flat).max(0.) * nose.slope).min(len);
            (0., h_cap, nose.flat)
        };
        let axial = n.dot(v);
        let inv_axial = if axial.abs() > 1e-12 { 1. / axial } else { 0. };
        let pv = v - n * axial;
        let ez = DVec3::Z - n * n.z;
        let ez2 = ez.length_squared();
        let ez_dot_pv = ez.dot(pv);
        let pv2 = pv.length_squared();
        let vv = v.length_squared();
        let inv_vv = if vv > 1e-15 { 1. / vv } else { 0. };
        let has_ball = nose.ball && nose.radius > 0.;
        let r_tip = if has_ball { nose.radius } else { 0. };
        let shift = n * r_tip;
        let sph_m = v.z * inv_vv;
        let sph_d = DVec3::Z - sph_m * v;
        let sph_a = sph_d.length_squared();
        let sph_inv_a = if sph_a >= 1e-18 { 1. / sph_a } else { 0. };
        let cone_ka = k * axial;
        let cone_denom = pv2 - cone_ka * cone_ka;
        let cone_ok = cone_denom > 1e-9 * (pv2 + cone_ka * cone_ka).max(1.);
        let cone_inv_denom = if cone_ok { 1. / cone_denom } else { 0. };
        let cone_m = if cone_ok {
            (ez_dot_pv - k * cone_ka * n.z) * cone_inv_denom
        } else {
            0.
        };
        let cyl_inv_pv2 = if pv2 > 1e-9 * pv2.max(1.) {
            1. / pv2
        } else {
            0.
        };
        let cyl_m = ez_dot_pv * cyl_inv_pv2;
        Self {
            start_xy: s.start.truncate(),
            start_z: s.start.z,
            max_r,
            len,
            n,
            v,
            axial,
            inv_axial,
            pv,
            ez,
            ez2,
            ez_dot_pv,
            pv2,
            inv_vv,
            k,
            h_lo,
            h_cap,
            r_base,
            has_ball,
            r_tip2: r_tip * r_tip,
            shift,
            sph_m,
            sph_d,
            sph_inv_a,
            cone_denom,
            cone_inv_denom,
            cone_ka,
            cone_m,
            cyl_inv_pv2,
            cyl_m,
            moving: s.delta != Vec3::ZERO,
        }
    }

    #[inline]
    fn intersect(&self, xy: Vec2) -> Option<Span> {
        let qx = (xy.x - self.start_xy.x) as f64;
        let qy = (xy.y - self.start_xy.y) as f64;
        let mut out = Span::new(f32::INFINITY, f32::NEG_INFINITY);
        let start_z = self.start_z;

        // 1. Optional spherical tip.
        if self.has_ball {
            let p = DVec3::new(qx - self.shift.x, qy - self.shift.y, -self.shift.z);
            let r2 = self.r_tip2;
            let v = self.v;
            let mut sphere_end = |b: f64| {
                let o = p - b * v;
                let h2 = r2 - (o.x * o.x + o.y * o.y);
                if h2 >= 0. {
                    let h = h2.sqrt();
                    let mid = -o.z;
                    out.extend(Span::new(
                        (mid - h) as f32 + start_z,
                        (mid + h) as f32 + start_z,
                    ));
                }
            };
            sphere_end(0.);
            if self.moving {
                sphere_end(1.);
                if self.inv_vv != 0. {
                    let m = self.sph_m;
                    let b = p.dot(v) * self.inv_vv;
                    let mut lo = -100000.0_f64;
                    let mut hi = 100000.0_f64;
                    let ok = if m.abs() < 1e-12 {
                        (-1e-8..=1. + 1e-8).contains(&b)
                    } else {
                        let inv_m = 1. / m;
                        let u = -b * inv_m;
                        let w = (1. - b) * inv_m;
                        lo = lo.max(u.min(w));
                        hi = hi.min(u.max(w));
                        lo <= hi + 1e-8
                    };
                    if ok {
                        let o = p - b * v;
                        if self.sph_inv_a == 0. {
                            if o.length_squared() <= r2 && hi >= lo {
                                out.extend(Span::new(lo as f32 + start_z, hi as f32 + start_z));
                            }
                        } else {
                            let mid = -self.sph_d.dot(o) * self.sph_inv_a;
                            let h2 =
                                (r2 - (o + mid * self.sph_d).length_squared()) * self.sph_inv_a;
                            if h2 >= 0. {
                                let h = h2.sqrt();
                                let a = lo.max(mid - h);
                                let b = hi.min(mid + h);
                                if b >= a {
                                    out.extend(Span::new(a as f32 + start_z, b as f32 + start_z));
                                }
                            }
                        }
                    }
                }
            }
        }

        let offset = self.n.x * qx + self.n.y * qy;
        let pp = DVec3::new(
            qx - self.n.x * offset,
            qy - self.n.y * offset,
            -self.n.z * offset,
        );
        let pv_dot_pp = self.pv.x * qx + self.pv.y * qy;
        let n = self.n;
        let axial = self.axial;
        let pv = self.pv;
        let ez = self.ez;
        let ez2 = self.ez2;
        let ez_dot_pv = self.ez_dot_pv;
        let pv2 = self.pv2;

        let mut sweep_band = |zlo: f64, zhi: f64, rb: f64, slope: f64, is_cone: bool| {
            if zhi <= zlo + 1e-12 {
                return;
            }
            let snz = slope * n.z;
            let ka = slope * axial;
            let pv2_minus_ka2 = if is_cone { self.cone_denom } else { pv2 };
            let pv2_plus_ka2 = pv2 + ka * ka;
            let mut cand = |m: f64, b: f64| {
                let mut lo = -100000.0_f64;
                let mut hi = 100000.0_f64;
                if m.abs() < 1e-12 {
                    if !(-1e-8..=1. + 1e-8).contains(&b) {
                        return;
                    }
                } else {
                    let inv_m = 1. / m;
                    let u = -b * inv_m;
                    let w = (1. - b) * inv_m;
                    lo = lo.max(u.min(w));
                    hi = hi.min(u.max(w));
                    if lo > hi + 1e-8 {
                        return;
                    }
                }
                let hm = n.z - m * axial;
                let h_off = offset - b * axial;
                if hm.abs() < 1e-12 {
                    if h_off < zlo - 1e-8 || h_off > zhi + 1e-8 {
                        return;
                    }
                } else {
                    let inv_hm = 1. / hm;
                    let u = (zlo - h_off) * inv_hm;
                    let w = (zhi - h_off) * inv_hm;
                    lo = lo.max(u.min(w));
                    hi = hi.min(u.max(w));
                    if lo > hi + 1e-8 {
                        return;
                    }
                }
                if hi < lo {
                    return;
                }
                let z0 = 0.5 * (lo + hi);
                let u_lo = lo - z0;
                let u_hi = hi - z0;
                let t0 = (m * z0 + b).clamp(0., 1.);
                let o_vec = pp + z0 * ez - t0 * pv;
                let h0 = (offset + z0 * n.z - t0 * axial).clamp(zlo, zhi);
                let r0 = rb + slope * h0;
                if hi - lo < 1e-6 {
                    if o_vec.length_squared() <= r0 * r0 + 1e-12 {
                        out.extend(Span::new(lo as f32 + start_z, hi as f32 + start_z));
                    }
                    return;
                }
                let d_vec = ez - m * pv;
                let rm = slope * hm;
                let qa =
                    (ez2 - snz * snz) - 2. * m * (ez_dot_pv - snz * ka) + m * m * pv2_minus_ka2;
                let qb = d_vec.dot(o_vec) - rm * r0;
                let qc = o_vec.length_squared() - r0 * r0;
                let qa_scale = (ez2 + snz * snz + m * m * pv2_plus_ka2).max(1.);
                let qa_eps = 1e-11 * qa_scale;
                if qa.abs() > qa_eps {
                    let disc = qb * qb - qa * qc;
                    if qa > 0. {
                        if disc < 0. {
                            return;
                        }
                        let s = disc.sqrt();
                        let q = -(qb + if qb >= 0. { s } else { -s });
                        let (r1, r2) = if q.abs() > 1e-30 {
                            let ra = q / qa;
                            let rb = qc / q;
                            (ra.min(rb), ra.max(rb))
                        } else {
                            (-s / qa, s / qa)
                        };
                        let a = u_lo.max(r1);
                        let b = u_hi.min(r2);
                        if b >= a {
                            out.extend(Span::new(
                                (z0 + a) as f32 + start_z,
                                (z0 + b) as f32 + start_z,
                            ));
                        }
                    } else if disc <= 0. {
                        out.extend(Span::new(lo as f32 + start_z, hi as f32 + start_z));
                    } else {
                        let s = disc.sqrt();
                        let q = -(qb + if qb >= 0. { s } else { -s });
                        let (r1, r2) = if q.abs() > 1e-30 {
                            let ra = q / qa;
                            let rb = qc / q;
                            (ra.min(rb), ra.max(rb))
                        } else {
                            (s / qa, -s / qa)
                        };
                        let a1 = u_lo;
                        let b1 = u_hi.min(r1);
                        if b1 >= a1 {
                            out.extend(Span::new(
                                (z0 + a1) as f32 + start_z,
                                (z0 + b1) as f32 + start_z,
                            ));
                        }
                        let a2 = u_lo.max(r2);
                        let b2 = u_hi;
                        if b2 >= a2 {
                            out.extend(Span::new(
                                (z0 + a2) as f32 + start_z,
                                (z0 + b2) as f32 + start_z,
                            ));
                        }
                    }
                } else if qb.abs() > 1e-12 * qa_scale.sqrt() {
                    let root = -qc / (2. * qb);
                    let (a, b) = if qb > 0. {
                        (u_lo, u_hi.min(root))
                    } else {
                        (u_lo.max(root), u_hi)
                    };
                    if b >= a {
                        out.extend(Span::new(
                            (z0 + a) as f32 + start_z,
                            (z0 + b) as f32 + start_z,
                        ));
                    }
                } else if qc <= 0. {
                    out.extend(Span::new(lo as f32 + start_z, hi as f32 + start_z));
                }
            };
            cand(0., 0.);
            if self.moving {
                cand(0., 1.);
                if is_cone {
                    if self.cone_inv_denom != 0. {
                        let b = (pv_dot_pp - self.cone_ka * (rb + slope * offset))
                            * self.cone_inv_denom;
                        cand(self.cone_m, b);
                    }
                } else if self.cyl_inv_pv2 != 0. {
                    cand(self.cyl_m, pv_dot_pp * self.cyl_inv_pv2);
                }
                if self.inv_axial != 0. {
                    let m = n.z * self.inv_axial;
                    cand(m, (offset - zlo) * self.inv_axial);
                    cand(m, (offset - zhi) * self.inv_axial);
                }
            }
        };

        sweep_band(self.h_lo, self.h_cap, self.r_base, self.k, true);
        if self.h_cap + 1e-9 < self.len {
            sweep_band(self.h_cap, self.len, self.max_r, 0., false);
        }
        (out.hi >= out.lo).then_some(out)
    }
}

#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy)]
enum PreparedKind {
    Oblique(PreparedOblique),
    Conic(PreparedConic),
    Generic(Sweep),
}

#[derive(Clone, Copy)]
pub struct PreparedSweep(PreparedKind);

impl Sweep {
    pub fn prepare(&self) -> PreparedSweep {
        if self.axis.x == 0.
            && self.axis.z == 0.
            && self.axis.y.abs() == 1.
            && (self.nose.is_none()
                || self.delta.y == 0.
                || (self.delta.x == 0. && self.delta.z == 0.))
        {
            return PreparedSweep(PreparedKind::Generic(*self));
        }
        if self.axis.x == 0. && self.axis.y == 0. {
            return PreparedSweep(PreparedKind::Generic(*self));
        }
        if let Some(profile) = self.nose {
            if profile.taper > 0. || profile.slope > 0. {
                return PreparedSweep(PreparedKind::Conic(PreparedConic::build(self, profile)));
            }
            return PreparedSweep(PreparedKind::Generic(*self));
        }
        PreparedSweep(PreparedKind::Oblique(PreparedOblique::build(self)))
    }
}

impl PreparedSweep {
    #[inline]
    pub fn intersect(&self, xy: Vec2) -> Option<Span> {
        match &self.0 {
            PreparedKind::Oblique(p) => p.intersect(xy),
            PreparedKind::Conic(p) => p.intersect(xy),
            PreparedKind::Generic(s) => s.intersect(xy),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Sweep {
    pub start: Vec3,
    pub delta: Vec3,
    pub axis: Vec3,
    pub r: f32,
    pub len: f32,
    pub ball: bool,
    pub nose: Option<Nose>,
    pub min: Vec3,
    pub max: Vec3,
}
impl Sweep {
    pub fn cutter(from: Point, to: Point, tool: &Tool) -> Self {
        if tool.taper > 0. {
            let max_r = tool.cutting_radius();
            let mut edge = Self::new(from, to, 0., tool.flute, max_r, false);
            if tool.ball && (from.a != to.a || from.c != to.c) {
                let r_tip = tool.diameter * 0.5;
                let start = from.pos + from.axis() * r_tip - edge.axis * r_tip;
                let finish = to.pos + to.axis() * r_tip - edge.axis * r_tip;
                let delta = finish - start;
                let extent = Vec3::new(
                    edge.axis.y.hypot(edge.axis.z),
                    edge.axis.x.hypot(edge.axis.z),
                    edge.axis.x.hypot(edge.axis.y),
                ) * max_r;
                let mut min = start - extent;
                let mut max = start + edge.axis * edge.len + extent;
                min = min.min(start + edge.axis * edge.len - extent);
                max = max.max(start + extent);
                min += delta.min(Vec3::ZERO);
                max += delta.max(Vec3::ZERO);
                edge.start = start;
                edge.delta = delta;
                edge.min = min;
                edge.max = max;
            }
            edge.nose = tool.nose();
            return edge;
        }
        let mut edge = Self::new(from, to, 0., tool.flute, tool.diameter * 0.5, tool.ball);
        edge.nose = tool.nose();
        edge
    }
    pub fn new(from: Point, to: Point, lo: f32, hi: f32, r: f32, ball: bool) -> Self {
        let axis = from.lerp(to, 0.5).axis().normalize();
        // A ball rotates about its centre. Applying a single midpoint normal to
        // both tips creates a spurious lateral cut even for a stationary ball.
        let offset = lo + if ball { r } else { 0. };
        let (start, delta) = if ball && (from.a != to.a || from.c != to.c) {
            let start = from.pos + from.axis() * offset;
            let finish = to.pos + to.axis() * offset;
            (start, finish - start)
        } else {
            (from.pos + axis * offset, to.pos - from.pos)
        };
        let len = (hi - lo - if ball { r } else { 0. }).max(0.);
        let extent = Vec3::new(
            axis.y.hypot(axis.z),
            axis.x.hypot(axis.z),
            axis.x.hypot(axis.y),
        ) * r;
        let mut min = start - extent;
        let mut max = start + axis * len + extent;
        min = min.min(start + axis * len - extent);
        max = max.max(start + extent);
        if ball {
            min = min.min(start - Vec3::splat(r));
            max = max.max(start + Vec3::splat(r));
        }
        min += delta.min(Vec3::ZERO);
        max += delta.max(Vec3::ZERO);
        Self {
            start,
            delta,
            axis,
            r,
            len,
            ball,
            nose: None,
            min,
            max,
        }
    }
    pub fn intersect(&self, xy: Vec2) -> Option<Span> {
        let q = xy - self.start.truncate();
        // In the transverse replays a vertical mill points along ±Y. For
        // axial plunges and constant-depth strokes, each row is exactly a
        // disk swept in XZ. Include the conical drill tip and ball cap.
        if self.axis.x == 0.
            && self.axis.z == 0.
            && self.axis.y.abs() == 1.
            && (self.nose.is_none()
                || self.delta.y == 0.
                || (self.delta.x == 0. && self.delta.z == 0.))
        {
            return self.transverse(xy);
        }
        if self.axis.x == 0. && self.axis.y == 0. {
            if self.axis.z < 0. {
                let mut m = *self;
                m.axis.z = 1.;
                m.start.z = -m.start.z;
                m.delta.z = -m.delta.z;
                return m.intersect(xy).map(|v| Span::new(-v.hi, -v.lo));
            }
            // Carry the intersection in f64, particularly near tangencies on long passes.
            let q = xy.as_dvec2() - self.start.truncate().as_dvec2();
            let v = self.delta.truncate().as_dvec2();
            let r2 = f64::from(self.r).powi(2);
            let dz = f64::from(self.delta.z);
            let z = f64::from(self.start.z);
            let d2 = v.length_squared();
            let (a, b) = if d2 < 1e-12 {
                if q.length_squared() > r2 {
                    return None;
                }
                (0., 1.)
            } else {
                let t = q.dot(v) / d2;
                let h2 = r2 - (q - v * t).length_squared();
                if h2 < 0. {
                    return None;
                }
                let h = (h2 / d2).sqrt();
                let a = (t - h).max(0.);
                let b = (t + h).min(1.);
                if a > b {
                    return None;
                }
                (a, b)
            };
            let mut s = Span::new(
                (z + (a * dz).min(b * dz)) as f32,
                (z + f64::from(self.len) + (a * dz).max(b * dz)) as f32,
            );
            if self.ball {
                // Extremum of z(t) - sqrt(r² - |p-xy(t)|²).
                let t = if d2 < 1e-12 {
                    if dz < 0. {
                        1.
                    } else {
                        0.
                    }
                } else {
                    let u = q.dot(v) / d2;
                    let c2 = r2 - (q - v * u).length_squared();
                    (u - dz * (c2.max(0.) / (d2 * (d2 + dz * dz))).sqrt()).clamp(a, b)
                };
                s.lo = (z + t * dz - (r2 - (q - v * t).length_squared()).max(0.).sqrt()) as f32;
            } else if let Some(nose) = self.nose {
                // The conical / toroidal lower surface is convex on the
                // admissible interval. Axial and level cuts have a closed form.
                let f = |t: f64| z + dz * t + nose.height((q - v * t).length());
                s.lo = if d2 < 1e-12 {
                    f(if dz < 0. { b } else { a })
                } else if dz == 0. {
                    f((q.dot(v) / d2).clamp(a, b))
                } else {
                    let (mut l, mut h) = (a, b);
                    for _ in 0..48 {
                        let t = (h - l) / 3.;
                        if f(l + t) < f(h - t) {
                            h -= t
                        } else {
                            l += t
                        }
                    }
                    f((l + h) * 0.5).min(f(a)).min(f(b))
                } as f32;
            }
            return Some(s);
        }
        if let Some(profile) = self.nose {
            if profile.taper > 0. || profile.slope > 0. {
                return self.oblique_conic(q, profile);
            }
            let span = self.oblique(q, false)?;
            return self.clip_profile(q, span, profile);
        }
        let mut span = self.oblique(q, false);
        if let Some(ball) = self.ball.then(|| self.oblique(q, true)).flatten() {
            match &mut span {
                Some(s) => s.extend(ball),
                None => span = Some(ball),
            }
        }
        span
    }

    /// Exact O(1) closed-form intersection of a vertical ray with a swept
    /// tapered ball/flat, V-cutter, or drill (optional spherical tip + cone
    /// frustum + optional upper cylindrical band). Zero iterative search.
    fn oblique_conic(&self, xy: Vec2, nose: Nose) -> Option<Span> {
        let n = self.axis.as_dvec3().normalize();
        let v = self.delta.as_dvec3();
        let max_r = self.r as f64;
        let len = self.len as f64;
        let k = if nose.taper > 0. {
            nose.taper
        } else {
            1. / nose.slope
        };
        let (h_lo, h_cap, r_base) = if nose.taper > 0. {
            if nose.ball {
                let r = nose.radius;
                let hyp = (1. + k * k).sqrt();
                let rt = r / hyp;
                let zt = r * (1. - k / hyp);
                let h_cap = (zt + (max_r - rt).max(0.) / k).min(len);
                (zt, h_cap, rt - k * zt)
            } else {
                let h_cap = ((max_r - nose.flat).max(0.) / k).min(len);
                (0., h_cap, nose.flat)
            }
        } else {
            let h_cap = ((max_r - nose.flat).max(0.) * nose.slope).min(len);
            (0., h_cap, nose.flat)
        };

        let mut out = Span::new(f32::INFINITY, f32::NEG_INFINITY);

        // 1. Optional spherical tip (ball center at start + n * r_tip).
        if nose.ball && nose.radius > 0. {
            let r_tip = nose.radius;
            let shift = n * r_tip;
            let p = DVec3::new(xy.x as f64 - shift.x, xy.y as f64 - shift.y, -shift.z);
            let ez = DVec3::Z;
            let r2 = r_tip * r_tip;
            let mut sphere_cand = |m: f64, b: f64| {
                let mut lo = -100000.0_f64;
                let mut hi = 100000.0_f64;
                if m.abs() < 1e-12 {
                    if !(-1e-8..=1. + 1e-8).contains(&b) {
                        return;
                    }
                } else {
                    let u = -b / m;
                    let w = (1. - b) / m;
                    lo = lo.max(u.min(w));
                    hi = hi.min(u.max(w));
                    if lo > hi + 1e-8 {
                        return;
                    }
                }
                let d = ez - m * v;
                let o = p - b * v;
                let a = d.length_squared();
                if a < 1e-18 {
                    if o.length_squared() > r2 {
                        return;
                    }
                } else {
                    let mid = -d.dot(o) / a;
                    let h2 = (r2 - (o + mid * d).length_squared()) / a;
                    if h2 < 0. {
                        return;
                    }
                    let h = h2.sqrt();
                    lo = lo.max(mid - h);
                    hi = hi.min(mid + h);
                }
                if hi >= lo {
                    out.extend(Span::new(
                        lo as f32 + self.start.z,
                        hi as f32 + self.start.z,
                    ));
                }
            };
            sphere_cand(0., 0.);
            let vv = v.length_squared();
            if vv > 1e-15 {
                sphere_cand(0., 1.);
                sphere_cand(v.z / vv, p.dot(v) / vv);
            }
        }

        // Helper for swept frustum (k > 0) or cylinder (k == 0) over h in [zlo, zhi].
        let p = xy.extend(0.).as_dvec3();
        let axial = n.dot(v);
        let offset = n.dot(p);
        let pv = v - n * axial;
        let pp = p - n * offset;
        let ez = DVec3::Z - n * n.z;
        let pv2 = pv.length_squared();
        let start_z = self.start.z;

        let mut sweep_band = |zlo: f64, zhi: f64, rb: f64, slope: f64| {
            if zhi <= zlo + 1e-12 {
                return;
            }
            let mut cand = |m: f64, b: f64| {
                let mut lo = -100000.0_f64;
                let mut hi = 100000.0_f64;
                let mut clip = |s: f64, o: f64, min_v: f64, max_v: f64| {
                    if s.abs() < 1e-12 {
                        return o >= min_v - 1e-8 && o <= max_v + 1e-8;
                    }
                    let u = (min_v - o) / s;
                    let w = (max_v - o) / s;
                    lo = lo.max(u.min(w));
                    hi = hi.min(u.max(w));
                    lo <= hi + 1e-8
                };
                if !clip(m, b, 0., 1.) || !clip(n.z - m * axial, offset - b * axial, zlo, zhi) {
                    return;
                }
                if hi < lo {
                    return;
                }
                // Recenter around z0 = 0.5 * (lo + hi) so o_vec and r0 stay O(1)
                // even when m and b are large near denom -> 0.
                let z0 = 0.5 * (lo + hi);
                let u_lo = lo - z0;
                let u_hi = hi - z0;
                let t0 = (m * z0 + b).clamp(0., 1.);
                let o_vec = pp + z0 * ez - t0 * pv;
                let h0 = (offset + z0 * n.z - t0 * axial).clamp(zlo, zhi);
                let r0 = rb + slope * h0;
                if hi - lo < 1e-6 {
                    if o_vec.length_squared() <= r0 * r0 + 1e-12 {
                        out.extend(Span::new(lo as f32 + start_z, hi as f32 + start_z));
                    }
                    return;
                }
                let d_vec = ez - m * pv;
                let hm = n.z - m * axial;
                let rm = slope * hm;
                let ez2 = ez.length_squared();
                let snz = slope * n.z;
                let qa = (ez2 - snz * snz) - 2. * m * (ez.dot(pv) - snz * slope * axial)
                    + m * m * (pv2 - (slope * axial).powi(2));
                let qb = d_vec.dot(o_vec) - rm * r0;
                let qc = o_vec.length_squared() - r0 * r0;
                let qa_scale = (ez2 + snz * snz + m * m * (pv2 + (slope * axial).powi(2))).max(1.);
                let qa_eps = 1e-11 * qa_scale;
                if qa.abs() > qa_eps {
                    let disc = qb * qb - qa * qc;
                    if qa > 0. {
                        if disc < 0. {
                            return;
                        }
                        let s = disc.sqrt();
                        let q = -(qb + if qb >= 0. { s } else { -s });
                        let (r1, r2) = if q.abs() > 1e-30 {
                            let ra = q / qa;
                            let rb = qc / q;
                            (ra.min(rb), ra.max(rb))
                        } else {
                            (-s / qa, s / qa)
                        };
                        let a = u_lo.max(r1);
                        let b = u_hi.min(r2);
                        if b >= a {
                            out.extend(Span::new(
                                (z0 + a) as f32 + start_z,
                                (z0 + b) as f32 + start_z,
                            ));
                        }
                    } else if disc <= 0. {
                        out.extend(Span::new(lo as f32 + start_z, hi as f32 + start_z));
                    } else {
                        let s = disc.sqrt();
                        let q = -(qb + if qb >= 0. { s } else { -s });
                        let (r1, r2) = if q.abs() > 1e-30 {
                            let ra = q / qa;
                            let rb = qc / q;
                            (ra.min(rb), ra.max(rb))
                        } else {
                            (s / qa, -s / qa)
                        };
                        let a1 = u_lo;
                        let b1 = u_hi.min(r1);
                        if b1 >= a1 {
                            out.extend(Span::new(
                                (z0 + a1) as f32 + start_z,
                                (z0 + b1) as f32 + start_z,
                            ));
                        }
                        let a2 = u_lo.max(r2);
                        let b2 = u_hi;
                        if b2 >= a2 {
                            out.extend(Span::new(
                                (z0 + a2) as f32 + start_z,
                                (z0 + b2) as f32 + start_z,
                            ));
                        }
                    }
                } else if qb.abs() > 1e-12 * qa_scale.sqrt() {
                    let root = -qc / (2. * qb);
                    let (a, b) = if qb > 0. {
                        (u_lo, u_hi.min(root))
                    } else {
                        (u_lo.max(root), u_hi)
                    };
                    if b >= a {
                        out.extend(Span::new(
                            (z0 + a) as f32 + start_z,
                            (z0 + b) as f32 + start_z,
                        ));
                    }
                } else if qc <= 0. {
                    out.extend(Span::new(lo as f32 + start_z, hi as f32 + start_z));
                }
            };
            cand(0., 0.);
            if pv2 > 1e-18 || axial.abs() > 1e-12 {
                cand(0., 1.);
            }
            let ka = slope * axial;
            let denom = pv2 - ka * ka;
            if denom > 1e-9 * (pv2 + ka * ka).max(1.) {
                let m = (pv.dot(ez) - slope * ka * n.z) / denom;
                let b = (pv.dot(pp) - ka * (rb + slope * offset)) / denom;
                cand(m, b);
            }
            if axial.abs() > 1e-12 {
                cand(n.z / axial, (offset - zlo) / axial);
                cand(n.z / axial, (offset - zhi) / axial);
            }
        };

        // 2. Truncated cone frustum band.
        sweep_band(h_lo, h_cap, r_base, k);
        // 3. Optional upper cylindrical band (if cone hits max_r before len).
        if h_cap + 1e-9 < len {
            sweep_band(h_cap, len, max_r, 0.);
        }

        (out.hi >= out.lo).then_some(out)
    }

    // A shaped mill is the intersection of its bounding cylinder with
    // radial disks whose radius is a concave function of axial height.
    // Minimise radial distance minus the available radius over the stroke,
    // then clip the line to the two roots of that convex clearance.
    fn clip_profile(&self, xy: Vec2, bound: Span, nose: Nose) -> Option<Span> {
        let n = self.axis.as_dvec3().normalize();
        let v = self.delta.as_dvec3();
        let axial = n.dot(v);
        let radial = v - n * axial;
        let radial2 = radial.length_squared();
        let max_r = self.r as f64;
        let len = self.len as f64;
        let radius = |h: f64| nose.radius_at(h, max_r);
        let cone_slope = if nose.taper > 0. {
            nose.taper
        } else if nose.slope > 0. {
            1. / nose.slope
        } else {
            0.
        };
        let (zt, h_cap) = if nose.taper > 0. {
            if nose.ball {
                let r = nose.radius;
                let hyp = (1. + nose.taper * nose.taper).sqrt();
                let rt = r / hyp;
                let zt = r * (1. - nose.taper / hyp);
                (zt, zt + (max_r - rt).max(0.) / nose.taper)
            } else {
                (0., (max_r - nose.flat).max(0.) / nose.taper)
            }
        } else if nose.slope > 0. {
            (0., (max_r - nose.flat).max(0.) * nose.slope)
        } else {
            (nose.radius, nose.radius)
        };
        let clearance = |z: f64| {
            let p = xy.as_dvec2().extend(z - self.start.z as f64);
            let h = n.dot(p);
            let d = p - n * h;
            let eval = |t: f64| (d - radial * t).length() - radius(h - axial * t);
            // Dot products after the local f32 basis change contain a
            // few ulps of perpendicular drift, even for a pure plunge.
            if axial.abs() < 1e-6 {
                return eval(if radial2 < 1e-18 {
                    0.
                } else {
                    (d.dot(radial) / radial2).clamp(0., 1.)
                });
            }
            let (t0, t1) = (h / axial, (h - len) / axial);
            let a = t0.min(t1).clamp(0., 1.);
            let b = t0.max(t1).clamp(0., 1.);
            if radial2 < 1e-12 {
                return eval(if axial > 0. { a } else { b });
            }
            if cone_slope > 0. {
                // Analytic O(1) minimum over the piecewise-smooth convex profile:
                // check endpoints, spherical cap minimum, conical minimum,
                // cylindrical cap minimum, and section breakpoints.
                let mut best = eval(a).min(eval(b));
                let tc = (d.dot(radial) / radial2).clamp(a, b);
                best = best.min(eval(tc));
                let t_raw = d.dot(radial) / radial2;
                let d_perp2 = (d.length_squared() - radial2 * t_raw * t_raw).max(0.);
                let m = cone_slope * axial;
                let denom2 = radial2 - m * m;
                if denom2 > 1e-18 {
                    let vr = radial2.sqrt();
                    let t_cone = (t_raw - m * d_perp2.sqrt() / (vr * denom2.sqrt())).clamp(a, b);
                    best = best.min(eval(t_cone));
                }
                if nose.ball {
                    let q_ball = p - n * nose.radius;
                    let v2 = v.length_squared();
                    if v2 > 1e-18 {
                        let t_ball = (q_ball.dot(v) / v2).clamp(a, b);
                        best = best.min(eval(t_ball));
                    }
                }
                for h_break in [zt, h_cap] {
                    let tb = (h - h_break) / axial;
                    if tb > a && tb < b {
                        best = best.min(eval(tb));
                    }
                }
                return best;
            }
            let t = minimize(a, b, &eval);
            eval(t).min(eval(a)).min(eval(b))
        };
        let (lo, hi) = (bound.lo as f64, bound.hi as f64);
        let (left, right) = (clearance(lo), clearance(hi));
        if left <= 0. && right <= 0. {
            return Some(bound);
        }
        let mid = if left <= 0. {
            lo
        } else if right <= 0. {
            hi
        } else {
            minimize(lo, hi, &clearance)
        };
        if clearance(mid) > 0. {
            return None;
        }
        let root = |mut outside: f64| {
            let mut inside = mid;
            for _ in 0..24 {
                let t = (inside + outside) * 0.5;
                if clearance(t) > 0. {
                    outside = t;
                } else {
                    inside = t;
                }
            }
            inside as f32
        };
        Some(Span::new(
            if left <= 0. { bound.lo } else { root(lo) },
            if right <= 0. { bound.hi } else { root(hi) },
        ))
    }
    fn transverse(&self, xy: Vec2) -> Option<Span> {
        // Fast exact closed-form transverse sweep for standard flat & ball mills
        // with arbitrary 3D delta (including delta.y != 0).
        if self.nose.is_none() && self.delta.y != 0. && (self.delta.x != 0. || self.delta.z != 0.) {
            let sy = self.axis.y as f64;
            let qx = xy.x as f64 - self.start.x as f64;
            let qy = xy.y as f64 - self.start.y as f64;
            let z0 = self.start.z as f64;
            let dx = self.delta.x as f64;
            let dy = self.delta.y as f64;
            let dz = self.delta.z as f64;
            let r = self.r as f64;
            let r2 = r * r;
            let mut out = Span::new(f32::INFINITY, f32::NEG_INFINITY);

            // 1. Cylinder over h(t) = sy * (qy - t * dy) in [0, len], t in [0, 1].
            let a0 = sy * qy;
            let da = sy * dy;
            let u = a0 / da;
            let w = (a0 - self.len as f64) / da;
            let t_lo = u.min(w).max(0.);
            let t_hi = u.max(w).min(1.);
            if t_lo <= t_hi {
                if dx.abs() < 1e-14 {
                    let h2 = r2 - qx * qx;
                    if h2 >= 0. {
                        let h = h2.sqrt();
                        let za = z0 + dz * t_lo;
                        let zb = z0 + dz * t_hi;
                        out.extend(Span::new((za.min(zb) - h) as f32, (za.max(zb) + h) as f32));
                    }
                } else {
                    let c_lo = t_lo.max(qx / dx - r / dx.abs());
                    let c_hi = t_hi.min(qx / dx + r / dx.abs());
                    if c_lo <= c_hi {
                        let off = r * dz / (dx.abs() * dx.hypot(dz));
                        let eval = |sign: f64| {
                            let t = (qx / dx + sign * off).clamp(c_lo, c_hi);
                            (z0 + dz * t + sign * (r2 - (qx - dx * t).powi(2)).max(0.).sqrt())
                                as f32
                        };
                        out.extend(Span::new(eval(-1.), eval(1.)));
                    }
                }
            }

            // 2. Optional spherical ball cap centered at start + t * delta.
            if self.ball {
                let d2 = dx * dx + dy * dy;
                let q2 = qx * qx + qy * qy;
                if d2 < 1e-18 {
                    let h2 = r2 - q2;
                    if h2 >= 0. {
                        let h = h2.sqrt();
                        out.extend(Span::new(
                            (z0 + dz.min(0.) - h) as f32,
                            (z0 + dz.max(0.) + h) as f32,
                        ));
                    }
                } else {
                    let qd = qx * dx + qy * dy;
                    let t_mid = qd / d2;
                    let rem2 = r2 - (q2 - qd * t_mid);
                    if rem2 >= 0. {
                        let dt = (rem2 / d2).sqrt();
                        let s_lo = (t_mid - dt).max(0.);
                        let s_hi = (t_mid + dt).min(1.);
                        if s_lo <= s_hi {
                            let off = dz * (rem2 / (d2 * (d2 + dz * dz))).sqrt();
                            let eval = |sign: f64| {
                                let t = (t_mid + sign * off).clamp(s_lo, s_hi);
                                let h2 = (rem2 - d2 * (t - t_mid).powi(2)).max(0.);
                                (z0 + dz * t + sign * h2.sqrt()) as f32
                            };
                            out.extend(Span::new(eval(-1.), eval(1.)));
                        }
                    }
                }
            }

            return (out.hi >= out.lo).then_some(out);
        }
        let a = (xy.y as f64 - self.start.y as f64) * self.axis.y as f64;
        let b = a - self.delta.y as f64 * self.axis.y as f64;
        if a.min(b) > self.len as f64 {
            return None;
        }
        let axial = a.max(b);
        let r = self.r as f64;
        let r2 = if axial < 0. {
            if !self.ball || axial < -r {
                return None;
            }
            r * r - axial * axial
        } else if let Some(n) = self.nose {
            n.radius_at(axial, r).powi(2)
        } else {
            r * r
        };
        let (x, z) = (xy.x as f64 - self.start.x as f64, self.start.z as f64);
        let (dx, dz) = (self.delta.x as f64, self.delta.z as f64);
        let nearest = if dx.abs() < 1e-14 {
            0.
        } else {
            (x / dx).clamp(0., 1.)
        };
        if (x - nearest * dx).powi(2) > r2 {
            return None;
        }
        if dz == 0. || dx.abs() < 1e-14 {
            let h = (r2 - (x - nearest * dx).powi(2)).max(0.).sqrt();
            return Some(Span::new(
                (z + dz.min(0.) - h) as f32,
                (z + dz.max(0.) + h) as f32,
            ));
        }
        let rad = r2.sqrt();
        let lo = (x / dx - rad / dx.abs()).max(0.);
        let hi = (x / dx + rad / dx.abs()).min(1.).max(lo);
        let off = rad * dz / (dx.abs() * dx.hypot(dz));
        let boundary = |sign: f64| {
            let t = (x / dx + sign * off).clamp(lo, hi);
            (z + dz * t + sign * (r2 - (x - dx * t).powi(2)).max(0.).sqrt()) as f32
        };
        Some(Span::new(boundary(-1.), boundary(1.)))
    }
    fn oblique(&self, xy: Vec2, sphere: bool) -> Option<Span> {
        // For a height z the closest feasible translation u is the projection
        // onto the sweep segment clamped by both caps. Each candidate u=m*z+b
        // yields a quadratic radial constraint and two linear intervals.
        let n = if sphere {
            DVec3::ZERO
        } else {
            self.axis.as_dvec3().normalize()
        };
        let v = self.delta.as_dvec3();
        let p = xy.extend(0.).as_dvec3();
        let axial = n.dot(v);
        let offset = n.dot(p);
        let perp = |x: DVec3| x - n * x.dot(n);
        let pv = perp(v);
        let pp = perp(p);
        let ez = perp(DVec3::Z);
        let mut out = Span::new(f32::INFINITY, f32::NEG_INFINITY);
        let mut candidate = |m: f64, b: f64| {
            let mut lo = -100000.;
            let mut hi = 100000.;
            let mut clip = |s: f64, o: f64, max: f64| {
                if s.abs() < 1e-12 {
                    return o >= -1e-8 && o <= max + 1e-8;
                }
                let u = -o / s;
                let w = (max - o) / s;
                lo = f64::max(lo, u.min(w));
                hi = f64::min(hi, u.max(w));
                lo <= hi + 1e-8
            };
            if !clip(m, b, 1.) || !clip(n.z - m * axial, offset - b * axial, self.len as f64) {
                return;
            }
            let d = ez - m * pv;
            let o = pp - b * pv;
            let a = d.length_squared();
            let radius2 = (self.r as f64).powi(2);
            if a < 1e-18 {
                if o.length_squared() > radius2 {
                    return;
                }
            } else {
                let mid = -d.dot(o) / a;
                let h2 = (radius2 - (o + mid * d).length_squared()) / a;
                if h2 < 0. {
                    return;
                }
                let h = h2.sqrt();
                lo = lo.max(mid - h);
                hi = hi.min(mid + h);
            }
            if hi >= lo {
                out.extend(Span::new(
                    lo as f32 + self.start.z,
                    hi as f32 + self.start.z,
                ))
            }
        };
        candidate(0., 0.);
        candidate(0., 1.);
        let vv = pv.length_squared();
        if vv > 1e-15 {
            candidate(ez.dot(pv) / vv, pp.dot(pv) / vv);
        }
        if axial.abs() > 1e-12 {
            candidate(n.z / axial, offset / axial);
            candidate(n.z / axial, (offset - self.len as f64) / axial);
        }
        (out.hi >= out.lo).then_some(out)
    }
    // Continuous conservative box test for the non-cuttable fixture.
    fn overlaps_jaw(&self, center: Vec3, size: Vec3) -> bool {
        let min = center - size * 0.5;
        let max = center + size * 0.5;
        if self.min.cmpge(max).any() || self.max.cmple(min).any() {
            return false;
        }
        if self.axis.x == 0. && self.axis.y == 0. {
            // A vertical cylinder with axial length L hits a jaw if its lower
            // centre comes within R of the jaw projected down by L, subject
            // to exact Z overlap. A ball additionally has a spherical cap.
            let p = self.start.as_dvec3();
            let v = self.delta.as_dvec3();
            let lo = min.as_dvec3();
            let hi = max.as_dvec3();
            let radius2 = f64::from(self.r).powi(2);
            if self.ball && segment_box_distance2(p, v, lo, hi, 0., 1.) < radius2 {
                return true;
            }
            if self.len == 0. {
                return false;
            }
            let floor = lo.z - f64::from(self.len);
            let (start, end) = if v.z.abs() < 1e-14 {
                if p.z <= floor || p.z >= hi.z {
                    return false;
                }
                (0., 1.)
            } else {
                let a = (floor - p.z) / v.z;
                let b = (hi.z - p.z) / v.z;
                (a.min(b).max(0.), a.max(b).min(1.))
            };
            return start < end
                && segment_box_distance2(p, v, DVec3::new(lo.x, lo.y, floor), hi, start, end)
                    < radius2;
        }
        let mut a = 0.0_f32;
        let mut b = 1.0_f32;
        for i in 0..3 {
            let d = self.delta[i];
            if d.abs() < 1e-8 {
                continue;
            }
            let x = (min[i] - (self.max[i] - d.max(0.))) / d;
            let y = (max[i] - (self.min[i] - d.min(0.))) / d;
            a = a.max(x.min(y));
            b = b.min(x.max(y));
        }
        a < b
    }
}

// Squared distance from an interval on a segment to an axis-aligned box.
// Between crossings of the six slab planes, clamped distance is quadratic.
fn segment_box_distance2(p: DVec3, v: DVec3, lo: DVec3, hi: DVec3, start: f64, end: f64) -> f64 {
    let mut knots = [start; 8];
    knots[1] = end;
    let mut n = 2;
    for i in 0..3 {
        if v[i].abs() < 1e-15 {
            continue;
        }
        for plane in [lo[i], hi[i]] {
            let t = (plane - p[i]) / v[i];
            if t > start && t < end {
                knots[n] = t;
                n += 1;
            }
        }
    }
    knots[..n].sort_unstable_by(f64::total_cmp);
    let mut best = f64::INFINITY;
    for ab in knots[..n].windows(2) {
        let mid = 0.5 * (ab[0] + ab[1]);
        let q = p + v * mid;
        let d = q - q.clamp(lo, hi);
        let tangent = DVec3::select(d.cmpeq(DVec3::ZERO), DVec3::ZERO, v);
        let t = (mid - d.dot(tangent) / tangent.length_squared().max(1e-25)).clamp(ab[0], ab[1]);
        let x = p + v * t;
        best = best.min(x.distance_squared(x.clamp(lo, hi)));
    }
    best
}

pub(crate) fn axis_wrap(from: Point, to: Point) -> f32 {
    // n(A,C) is on the unit sphere. Its speed along the interpolated
    // segment is hypot(dA, sin(A)*dC). Half the maximum speed bounds
    // deviation from the midpoint, including a reversal through A=0.
    let da = (to.a - from.a).to_radians();
    let dc = (to.c - from.c).to_radians();
    if dc == 0. {
        return 0.5 * da.abs();
    }
    let sin = from.a.abs().max(to.a.abs()).min(90.).to_radians().sin();
    0.5 * da.hypot(dc * sin)
}
pub fn bodies(setup: &Setup, m: &Motion, to: Point) -> [(Sweep, &'static str); 6] {
    bodies_at(setup, m.from, to, m.tool)
}
pub(crate) fn bodies_at(
    setup: &Setup,
    from: Point,
    to: Point,
    tool_idx: usize,
) -> [(Sweep, &'static str); 6] {
    let t = &setup.tools[tool_idx];
    let shank_r = t.max_shank() * 0.5;
    let l = t.length;
    // Angular interpolation uses a fixed mid-axis per microsegment. Enclose the
    // orientation error of non-cutting bodies and allow for the cell diagonal.
    let angular = axis_wrap(from, to);
    let shape = |a: f32, b: f32, r: f32, ball| {
        let pad = if a > 0. && b > a {
            angular * (b + r) + 0.71 * setup.pitch
        } else {
            0.
        };
        Sweep::new(from, to, a - pad, b + pad, r + pad, ball)
    };
    [
        (Sweep::cutter(from, to, t), "刀刃"),
        (shape(t.flute, l, shank_r, false), "刀杆"),
        (shape(l, l + 14., t.holder * 0.5, false), "刀柄"),
        (shape(l + 3., l + 12., 29., false), "主轴鼻端"),
        (shape(l + 12., l + 250., 47., false), "主轴及冷却管"),
        (
            shape(
                l + crate::machine::HEAD_BOTTOM,
                l + 216.,
                crate::machine::HEAD_RADIUS,
                false,
            ),
            "主轴箱",
        ),
    ]
}
pub fn mechanical(
    setup: &Setup,
    from: Point,
    to: Point,
    bodies: &[(Sweep, &str)],
    gauge: f32,
) -> Result<(), String> {
    // Tool centre point programming. Travel in world space is checked after the A/C transform.
    let xyz = setup.fixture(to).transform_point3(to.pos);
    let begin = setup.fixture(from).transform_point3(from.pos);
    let turn = ((to.a - from.a).abs() + (to.c - from.c).abs()).to_radians();
    // Upper bound on world-space departure from the chord during table rotation.
    let arm = from.pos.length().max(to.pos.length())
        + setup.height
        + setup.lift()
        + crate::machine::PIVOT_DEPTH;
    let error = turn * (turn * arm + 2. * to.pos.distance(from.pos)) / 8.;
    let extent = begin.abs().max(xyz.abs()) + error;
    let tilt_limit = if setup.drive.full_tilt { 90. } else { 40. };
    if to.a.abs().max(from.a.abs()) > tilt_limit
        || extent.x > 134.
        || extent.y > 145.
        || begin.z.min(xyz.z) - error < -75.
        || begin.z.max(xyz.z) + error > 225.
    {
        return Err("超出机床行程或转台摆角限制".into());
    }
    // In the carriage frame the trunnion supports stay fixed and the
    // spindle moves by +Y, equivalent to the real saddle moving by -Y.
    if extent.x + crate::machine::HEAD_RADIUS + 2. >= 151. {
        let min_z = begin.z.min(xyz.z) - error;
        let yy = (begin.y.min(xyz.y) - error, begin.y.max(xyz.y) + error);
        for (body, name) in bodies {
            if body.len == 0. && !body.ball {
                continue;
            }
            let axial =
                (body.start - from.pos).dot(body.axis) - if body.ball { body.r } else { 0. };
            for (x, half, z) in [
                (151., 30., 3.),
                (161., 38., 11.),
                (169., 49., 22.),
                (180., 61., 34.),
                (186., 102., 53.),
                (152., 68., 23.),
            ] {
                if extent.x + body.r >= x
                    && min_z + axial <= z
                    && yy.0 <= half + body.r
                    && yy.1 >= -half - body.r
                {
                    return Err(format!("{name}与转台支座或线缆保护区干涉"));
                }
            }
        }
    }
    if xyz.z.max(begin.z) + gauge + error > crate::machine::GAUGE_LIMIT + 1e-4 {
        return Err("刀具伸出量与 Z 轴滑枕行程冲突".into());
    }
    let jaws = if setup.jaw > 0. {
        setup.jaws()
    } else {
        Vec::new()
    };
    let tilt = axis_wrap(from, to);
    for (index, (s, name)) in bodies.iter().enumerate() {
        // The cutting edge itself has no radial grid allowance. Enclose its
        // orientation change before testing fixed mechanical structures.
        let envelope;
        let s = if index == 0 && tilt > 1e-7 {
            let length = s.len + if s.ball { s.r } else { 0. };
            let wrap = tilt * (length + s.r);
            envelope = Sweep::new(from, to, -wrap, length + wrap, s.r + wrap, s.ball);
            &envelope
        } else {
            s
        };
        // For a side approach the head may overhang the finite table.
        // A separating plane normal to the horizontal projection of its
        // axis must clear the entire swept cylinder, not just its centre.
        // Keep the standard machine's original infinite guards.
        let clearance = if setup.drive.full_tilt && setup.bonded && s.axis.z < 0.99999 {
            let u = s.axis.truncate().normalize();
            s.start.truncate().dot(u) + s.delta.truncate().dot(u).min(0.)
                - s.r * if s.ball { 1. } else { s.axis.z.abs() }
        } else {
            f32::NEG_INFINITY
        };
        // The screw circle and flange fit in R115. R162 encloses even the
        // corners of the tilting cheeks. Fixed supports are checked above.
        if setup.bonded && s.min.z < -setup.height - 0.00001 && clearance <= 115.1 {
            return Err(format!("{name}与粘接底板干涉"));
        }
        let deck = -setup.height - setup.lift();
        // The rotating face (R145 plus the index mark) is 19 mm thick.
        // The wider carrier below it stays inside the R162 envelope.
        if (s.min.z < deck - 0.00001 && clearance <= 146.)
            || (s.min.z < deck - 19. && clearance <= 162.)
        {
            return Err(format!("{name}与工作台保护平面干涉"));
        }
        if s.min.z >= -setup.height + setup.jaw {
            continue;
        }
        if setup.rails().any(|(c, d)| s.overlaps_jaw(c, d)) {
            return Err(format!("{name}与平行垫铁干涉"));
        }
        if jaws.iter().any(|(c, d)| s.overlaps_jaw(*c, *d)) {
            return Err(format!("{name}与夹爪干涉"));
        }
        if jaws
            .iter()
            .map(Setup::shoe)
            .any(|(c, d)| s.overlaps_jaw(c, d))
        {
            return Err(format!("{name}与夹爪固定座干涉"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod conic_tests {
    use super::*;
    use crate::program::Profile;

    fn lcg(state: &mut u64) -> f32 {
        *state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((*state >> 33) as f32) / (u32::MAX as f32 * 0.5) - 1.0
    }

    #[test]
    fn oblique_conic_matches_clip_profile() {
        let tools = [
            // Tapered ball (impeller-like)
            Tool {
                id: 1,
                diameter: 3.0,
                flute: 18.0,
                length: 40.0,
                holder: 32.0,
                ball: true,
                profile: Profile::Standard,
                angle: 0.,
                tip: 0.,
                corner: 0.,
                shank: 0.,
                taper: 5.0,
                teeth: 4,
            },
            // Tapered flat
            Tool {
                id: 2,
                diameter: 4.0,
                flute: 20.0,
                length: 40.0,
                holder: 32.0,
                ball: false,
                profile: Profile::Standard,
                angle: 0.,
                tip: 0.,
                corner: 0.,
                shank: 0.,
                taper: 8.0,
                teeth: 4,
            },
            // 90 deg V-cutter (gear chamfer)
            Tool {
                id: 3,
                diameter: 10.0,
                flute: 15.0,
                length: 40.0,
                holder: 32.0,
                ball: false,
                profile: Profile::V,
                angle: 90.0,
                tip: 0.4,
                corner: 0.,
                shank: 0.,
                taper: 0.,
                teeth: 4,
            },
            // 118 deg drill
            Tool {
                id: 4,
                diameter: 8.0,
                flute: 25.0,
                length: 45.0,
                holder: 32.0,
                ball: false,
                profile: Profile::Drill,
                angle: 118.0,
                tip: 0.0,
                corner: 0.,
                shank: 0.,
                taper: 0.,
                teeth: 4,
            },
        ];

        let mut seed = 0x1234_5678_9abc_def0u64;
        let mut worst = 0.0f32;
        let mut mismatches = 0usize;
        for tool in &tools {
            let nose = tool.nose().unwrap();
            for case in 0..400 {
                let a = (lcg(&mut seed) * 0.5 + 0.5) * 120.0;
                let c = lcg(&mut seed) * 180.0;
                let from = Point {
                    pos: Vec3::new(
                        lcg(&mut seed) * 10.,
                        lcg(&mut seed) * 10.,
                        lcg(&mut seed) * 10.,
                    ),
                    a,
                    c,
                };
                let to = Point {
                    pos: from.pos
                        + Vec3::new(
                            lcg(&mut seed) * 8.,
                            lcg(&mut seed) * 8.,
                            lcg(&mut seed) * 8.,
                        ),
                    a,
                    c,
                };
                let sw = Sweep::cutter(from, to, tool);
                if sw.axis.x == 0. && sw.axis.y == 0. {
                    continue;
                }
                for _ in 0..8 {
                    let xy = Vec2::new(
                        sw.min.x + (lcg(&mut seed) * 0.5 + 0.5) * (sw.max.x - sw.min.x),
                        sw.min.y + (lcg(&mut seed) * 0.5 + 0.5) * (sw.max.y - sw.min.y),
                    );
                    let q = xy - sw.start.truncate();
                    let ref_span = sw
                        .oblique(q, false)
                        .and_then(|s| sw.clip_profile(q, s, nose));
                    let fast_span = sw.oblique_conic(q, nose);
                    let prep_span = sw.prepare().intersect(xy);
                    assert_eq!(fast_span.is_some(), prep_span.is_some());
                    if let (Some(a), Some(b)) = (fast_span, prep_span) {
                        assert!((a.lo - b.lo).abs().max((a.hi - b.hi).abs()) < 1e-4);
                    }
                    let diff = match (ref_span, fast_span) {
                        (None, None) => 0.0,
                        (Some(a), Some(b)) => (a.lo - b.lo).abs().max((a.hi - b.hi).abs()),
                        (Some(a), None) => a.length().max(0.01),
                        (None, Some(b)) => b.length().max(0.01),
                    };
                    if diff > 1e-3 {
                        mismatches += 1;
                        if mismatches <= 5 {
                            eprintln!(
                                "MISMATCH tool={} case={} diff={:.5} ref={:?} fast={:?} axis={:?} delta={:?} q={:?}",
                                tool.id, case, diff, ref_span, fast_span, sw.axis, sw.delta, q
                            );
                        }
                    }
                    worst = worst.max(diff);
                }
            }
            // Also test exact degenerate angles (45 deg for 90 deg V-bit, 59 deg for 118 deg drill, etc.)
            for &a in &[15.0f32, 30.0, 45.0, 59.0, 60.0, 89.9, 90.0] {
                for &delta in &[
                    Vec3::ZERO,
                    Vec3::new(5.0, 0.0, 0.0),
                    Vec3::new(0.0, 5.0, 0.0),
                    Vec3::new(0.0, 0.0, 5.0),
                    Vec3::new(3.0, 4.0, 0.0),
                    Vec3::new(0.0, 5.0, 5.0),
                    Vec3::new(0.0, 5.0, -5.0),
                ] {
                    let from = Point {
                        pos: Vec3::ZERO,
                        a,
                        c: 0.0,
                    };
                    let to = Point {
                        pos: delta,
                        a,
                        c: 0.0,
                    };
                    let sw = Sweep::cutter(from, to, tool);
                    for i in -10..=10 {
                        for j in -10..=10 {
                            let xy = Vec2::new(i as f32 * 0.6 + 0.013, j as f32 * 0.6 - 0.017);
                            let q = xy - sw.start.truncate();
                            let ref_span = sw
                                .oblique(q, false)
                                .and_then(|s| sw.clip_profile(q, s, nose));
                            let fast_span = sw.oblique_conic(q, nose);
                            let diff = match (ref_span, fast_span) {
                                (None, None) => 0.0,
                                (Some(a), Some(b)) => (a.lo - b.lo).abs().max((a.hi - b.hi).abs()),
                                (Some(a), None) => a.length().max(0.01),
                                (None, Some(b)) => b.length().max(0.01),
                            };
                            if diff > 1e-3 {
                                mismatches += 1;
                                if mismatches <= 15 {
                                    eprintln!(
                                        "DEGEN MISMATCH tool={} a={} delta={:?} xy={:?} diff={:.5} ref={:?} fast={:?}",
                                        tool.id, a, delta, xy, diff, ref_span, fast_span
                                    );
                                }
                            }
                            worst = worst.max(diff);
                        }
                    }
                }
            }
        }
        assert_eq!(mismatches, 0, "mismatches={mismatches} worst={worst}");
    }
}
