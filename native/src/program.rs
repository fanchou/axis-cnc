//! TCP program in the work coordinate system. Coordinates are millimetres, angles degrees.
mod pages;
use glam::{vec3, Mat4, Vec2, Vec3};
pub use pages::Moves;
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Profile {
    #[default]
    Standard,
    Drill,
    V,
    Bull,
    #[serde(rename = "micro_ball")]
    MicroBall,
}

/// Radial section measured from the programmed tip. Supports conical/V tips,
/// bull fillets, and tapered ball/flat flutes whose radius grows linearly.
#[derive(Debug, Clone, Copy)]
pub struct Nose {
    pub flat: f64,
    pub slope: f64,
    pub radius: f64,
    pub ball: bool,
    pub taper: f64,
}
impl Nose {
    pub fn height(self, d: f64) -> f64 {
        if self.taper > 0. {
            if self.ball {
                let r = self.radius;
                let hyp = (1. + self.taper * self.taper).sqrt();
                let rt = r / hyp;
                let zt = r * (1. - self.taper / hyp);
                if d <= rt {
                    r - (r * r - d * d).max(0.).sqrt()
                } else {
                    zt + (d - rt) / self.taper
                }
            } else {
                (d - self.flat).max(0.) / self.taper
            }
        } else {
            let u = (d - self.flat).max(0.);
            if self.radius > 0. {
                self.radius - (self.radius * self.radius - u * u).max(0.).sqrt()
            } else {
                u * self.slope
            }
        }
    }
    pub fn radius_at(self, h: f64, max_r: f64) -> f64 {
        let h = h.max(0.);
        if self.taper > 0. {
            if self.ball {
                let r = self.radius;
                let hyp = (1. + self.taper * self.taper).sqrt();
                let rt = r / hyp;
                let zt = r * (1. - self.taper / hyp);
                if h <= zt {
                    (h * (2. * r - h).max(0.)).sqrt().min(max_r)
                } else {
                    (rt + (h - zt) * self.taper).min(max_r)
                }
            } else {
                (self.flat + h * self.taper).min(max_r)
            }
        } else if self.radius > 0. {
            let u = (self.radius - h).max(0.);
            (self.flat + (self.radius * self.radius - u * u).max(0.).sqrt()).min(max_r)
        } else {
            (self.flat + h / self.slope).min(max_r)
        }
    }
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Tool {
    pub id: u32,
    pub diameter: f32,
    pub flute: f32,
    pub length: f32,
    pub holder: f32,
    #[serde(default)]
    pub ball: bool,
    #[serde(default)]
    pub profile: Profile,
    #[serde(default)]
    pub angle: f32,
    #[serde(default)]
    pub tip: f32,
    #[serde(default)]
    pub corner: f32,
    #[serde(default)]
    pub shank: f32,
    #[serde(default)]
    pub taper: f32,
    pub teeth: u32,
}
impl Tool {
    pub(crate) fn is_micro(&self) -> bool {
        self.profile == Profile::MicroBall
    }

    pub fn max_shank(&self) -> f32 {
        self.shank.max(self.diameter)
    }
    pub fn cutting_radius(&self) -> f32 {
        if self.taper > 0. {
            self.radius_at(self.flute).max(self.diameter * 0.5)
        } else {
            self.diameter * 0.5
        }
    }
    pub fn nose(&self) -> Option<Nose> {
        if self.taper > 0. {
            let taper = (self.taper as f64).to_radians().tan();
            return Some(Nose {
                flat: if self.ball {
                    0.
                } else {
                    self.diameter as f64 * 0.5
                },
                slope: 0.,
                radius: if self.ball {
                    self.diameter as f64 * 0.5
                } else {
                    0.
                },
                ball: self.ball,
                taper,
            });
        }
        match self.profile {
            Profile::Standard => None,
            Profile::Bull => Some(Nose {
                flat: (self.diameter as f64) * 0.5 - self.corner as f64,
                radius: self.corner as f64,
                slope: 0.,
                ball: false,
                taper: 0.,
            }),
            _ => Some(Nose {
                flat: self.tip as f64 * 0.5,
                slope: 1. / (self.angle as f64 * 0.5).to_radians().tan(),
                radius: 0.,
                ball: false,
                taper: 0.,
            }),
        }
    }
    pub fn rise(&self, distance: f32) -> f32 {
        let r = self.diameter * 0.5;
        if self.taper > 0. {
            self.nose().map_or(0., |n| n.height(distance as f64) as f32)
        } else if self.ball {
            r - (r * r - distance * distance).max(0.).sqrt()
        } else {
            self.nose().map_or(0., |n| n.height(distance as f64) as f32)
        }
    }
    pub fn radius_at(&self, z: f32) -> f32 {
        let r = self.diameter * 0.5;
        let cap = if self.shank > 0. {
            self.shank * 0.5
        } else if self.taper > 0. {
            self.holder * 0.5
        } else {
            r
        };
        if self.taper > 0. {
            let max_r = cap.max(r);
            return self
                .nose()
                .map_or(r, |n| n.radius_at(z as f64, max_r as f64) as f32);
        }
        if z > self.flute && self.shank > self.diameter {
            let sr = self.shank * 0.5;
            let tr = ((self.shank - self.diameter) * 0.5).min((self.length - self.flute).max(0.));
            if tr <= 1e-6 || z >= self.flute + tr {
                return sr;
            }
            return r + (sr - r) * ((z - self.flute) / tr);
        }
        let c = if self.ball { r } else { self.corner };
        if c > 0. && z < c {
            return r - c + (z * (2. * c - z)).sqrt();
        }
        if let Some(n) = self.nose().filter(|n| n.slope > 0.) {
            return (self.tip * 0.5 + z / n.slope as f32).min(r);
        }
        r
    }
    fn validate_profile(&self) -> Result<(), String> {
        let valid = match self.profile {
            // Opt in to a single modelled assembly. Keep the ordinary
            // diameter/pitch rule intact even for a tapered standard ball.
            Profile::MicroBall => {
                self.ball
                    && self.diameter == 0.18
                    && self.taper == 1.
                    && self.flute == 36.
                    && self.length == 41.
                    && self.shank == 5.
                    && self.holder == 18.
                    && self.teeth == 2
                    && self.tip == 0.
                    && self.angle == 0.
                    && self.corner == 0.
            }
            Profile::Standard => self.tip == 0. && self.angle == 0. && self.corner == 0.,
            Profile::Bull => {
                !self.ball
                    && self.taper == 0.
                    && self.tip == 0.
                    && self.angle == 0.
                    && self.corner > 0.
                    && self.corner < self.diameter * 0.5
            }
            Profile::Drill | Profile::V => {
                !self.ball
                    && self.taper == 0.
                    && (20.0..=175.).contains(&self.angle)
                    && self.corner == 0.
                    && self.tip >= 0.
                    && self.tip < self.diameter
                    && (self.profile == Profile::V || self.tip == 0.)
            }
        };
        let shank_ok =
            self.shank == 0. || (self.shank >= self.diameter && self.shank <= self.holder);
        let taper_ok = self.taper == 0.
            || (self.taper > 0.
                && self.taper <= 30.
                && self.radius_at(self.flute) * 2. <= self.holder + 1e-4);
        let rise_ok = if self.taper > 0. {
            !self.ball || self.diameter * 0.5 <= self.flute
        } else {
            self.rise(self.diameter * 0.5) <= self.flute
        };
        if !valid || !shank_ok || !taper_ok || !rise_ok {
            return Err(format!("T{} 刀头或刀杆参数冲突。锥角、锥度(0–30°)、加强杆径(刀径至夹头径)、平尖与圆鼻须有效且刃长须覆盖刀尖",self.id));
        }
        Ok(())
    }
}
#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Drive {
    /// Optional long-travel trunnion and raised carrier. Never inferred from NC.
    pub full_tilt: bool,
    /// 26 mm spacer on the long-travel bonded fixture, below the contact face.
    pub riser_26: bool,
    pub a_deg_s: f32,
    pub c_deg_s: f32,
    pub rpm_per_second: f32,
    pub power_kw: f32,
    pub torque_nm: f32,
    pub change_seconds: f32,
    pub pockets: usize,
}
impl Default for Drive {
    fn default() -> Self {
        Self {
            full_tilt: false,
            riser_26: false,
            a_deg_s: 90.,
            c_deg_s: 90.,
            rpm_per_second: 4800.,
            power_kw: 7.5,
            torque_nm: 18.,
            change_seconds: 3.,
            pockets: crate::atc::DEFAULT_POCKETS,
        }
    }
}
#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Tolerance {
    pub rough_stock_mm: f32,
    pub over_mm: f32,
    pub left_mm: f32,
}
impl Default for Tolerance {
    fn default() -> Self {
        Self {
            rough_stock_mm: 0.15,
            over_mm: 0.02,
            left_mm: 0.05,
        }
    }
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Setup {
    #[serde(default)]
    pub tolerance: Tolerance,
    #[serde(default)]
    pub drive: Drive,
    pub width: f32,
    pub depth: f32,
    pub height: f32,
    pub round: bool,
    pub pitch: f32,
    pub jaw: f32,
    #[serde(default)]
    pub parallels: bool,
    /// Ideal bonded workholding on the active machine's carrier.
    #[serde(default)]
    pub bonded: bool,
    #[serde(default)]
    pub precise_arcs: bool,
    pub rapid: f32,
    pub accel: f32,
    pub tools: Vec<Tool>,
    #[serde(default)]
    pub material: String,
    pub kc: f32,
    pub density: f32,
}
impl Default for Setup {
    fn default() -> Self {
        Self {
            tolerance: Tolerance::default(),
            drive: Drive::default(),
            width: 124.,
            depth: 124.,
            height: 32.,
            round: true,
            pitch: 0.25,
            jaw: 7.,
            parallels: false,
            bonded: false,
            precise_arcs: false,
            rapid: 9000.,
            accel: 650.,
            material: "aluminum".into(),
            kc: 750.,
            density: 2.7,
            tools: vec![
                Tool {
                    id: 1,
                    diameter: 10.,
                    flute: 25.,
                    length: 44.,
                    holder: 28.,
                    ball: false,
                    profile: Profile::Standard,
                    angle: 0.,
                    tip: 0.,
                    corner: 0.,
                    shank: 0.,
                    taper: 0.,
                    teeth: 4,
                },
                Tool {
                    id: 2,
                    diameter: 6.,
                    flute: 24.,
                    length: 42.,
                    holder: 24.,
                    ball: true,
                    profile: Profile::Standard,
                    angle: 0.,
                    tip: 0.,
                    corner: 0.,
                    shank: 0.,
                    taper: 0.,
                    teeth: 2,
                },
            ],
        }
    }
}
impl Setup {
    pub fn validate(&self) -> Result<(), String> {
        if !(5.0..=192.).contains(&self.width)
            || !(5.0..=192.).contains(&self.depth)
            || !(2.0..=80.).contains(&self.height)
            || (!self.round && self.width.hypot(self.depth) > 196.)
            || (self.round && self.width != self.depth)
        {
            return Err("毛坯需适配 Ø196 mm 工作台，高度 2–80 mm，圆坯长宽应相等".into());
        }
        if !(0.025..=1.).contains(&self.pitch)
            || (self.width / self.pitch).ceil() * (self.depth / self.pitch).ceil() > 1_600_000.
        {
            return Err("网格间距应在 0.025–1 mm，采样点上限 160 万，请增大间距".into());
        }
        if self.bonded && (self.parallels || self.jaw != 0.) {
            return Err("粘接底板与夹爪、垫铁不可同时启用".into());
        }
        if self.parallels && (self.round || self.depth < 20. || self.jaw <= 0.) {
            return Err("使用平行垫铁需要深度至少 20 mm 的方坯和夹爪".into());
        }
        if !(0.0..=self.height).contains(&self.jaw)
            || !(100.0..=30000.).contains(&self.rapid)
            || !(10.0..=5000.).contains(&self.accel)
            || !(0.1..=25.).contains(&self.density)
            || !(1.0..=10000.).contains(&self.kc)
        {
            return Err("请检查装夹高度、快移、加速度或材料参数".into());
        }
        if !(0.1..=720.).contains(&self.drive.a_deg_s)
            || !(0.1..=720.).contains(&self.drive.c_deg_s)
        {
            return Err("回转轴限速应为 0.1–720 度/秒".into());
        }
        if !(0.0..=10.).contains(&self.tolerance.rough_stock_mm) {
            return Err("粗加工留量应为 0–10 mm".into());
        }
        if !(0.0..=80.).contains(&self.tolerance.over_mm)
            || !(0.0..=80.).contains(&self.tolerance.left_mm)
        {
            return Err("上表面过切与欠切公差应为 0–80 mm".into());
        }
        if !(50.0..=100000.).contains(&self.drive.rpm_per_second)
            || !(0.01..=500.).contains(&self.drive.power_kw)
            || !(0.01..=2000.).contains(&self.drive.torque_nm)
            || !(0.1..=300.).contains(&self.drive.change_seconds)
            || !(crate::atc::DEFAULT_POCKETS..=crate::atc::POCKETS).contains(&self.drive.pockets)
        {
            return Err("主轴升降速、额定功率、扭矩、换刀时间或刀库容量(8–16)超出范围".into());
        }
        if self.tools.is_empty() || self.tools.len() > 64 {
            return Err("请定义 1–64 把刀具".into());
        }
        for (i, t) in self.tools.iter().enumerate() {
            t.validate_profile()?;
            let min_d = if t.taper > 0. {
                (self.pitch * 1.6).max(0.4)
            } else {
                (self.pitch * 2.0).max(0.5)
            };
            if !(1..=9999).contains(&t.id)
                || self.tools[..i].iter().any(|q| q.id == t.id)
                || !(1..=16).contains(&t.teeth)
                || if t.is_micro() {
                    self.pitch > 0.25
                } else {
                    !(min_d..=25.).contains(&t.diameter)
                }
                || !(t.diameter * 0.5..=t.length).contains(&t.flute)
                || !(4.0..=110.).contains(&t.length)
                || !(t.diameter.max(12.)..=50.).contains(&t.holder)
            {
                return Err(format!("T{} 参数无效。刀号须唯一，直径须有效，半径 ≤ 刃长 ≤ 伸出量，夹头直径 12–50 mm 且不小于刀径",t.id));
            }
        }
        Ok(())
    }
    // Plate top is 0 in the machine model. The A axis pivots at -27.
    pub fn lift(&self) -> f32 {
        if self.bonded {
            if self.drive.full_tilt && self.drive.riser_26 {
                36.
            } else if self.drive.full_tilt {
                10.
            } else {
                6.
            }
        } else if self.parallels {
            8.
        } else {
            0.
        }
    }
    pub fn rails(&self) -> impl Iterator<Item = (Vec3, Vec3)> + '_ {
        [-1., 1.]
            .into_iter()
            .filter(|_| self.parallels)
            .map(|sign| {
                (
                    vec3(
                        0.,
                        sign * (self.depth * 0.5 - 2.5),
                        -self.height - self.lift() * 0.5,
                    ),
                    vec3(self.width, 5., self.lift()),
                )
            })
    }
    pub fn fixture(&self, p: Point) -> Mat4 {
        let depth = crate::machine::PIVOT_DEPTH;
        Mat4::from_translation(-Vec3::Z * depth)
            * Mat4::from_rotation_x(p.a.to_radians())
            * Mat4::from_rotation_z(p.c.to_radians())
            * Mat4::from_translation(Vec3::Z * (self.height + self.lift() + depth))
    }
    pub fn jaws(&self) -> Vec<(Vec3, Vec3)> {
        if self.jaw == 0. {
            return vec![];
        }
        let mut out = vec![];
        for s in [-1., 1.] {
            let z = -self.height + (self.jaw - self.lift()) * 0.5;
            out.push((
                vec3(0., s * (self.depth * 0.5 + 6.), z),
                vec3(
                    if self.round {
                        18.
                    } else {
                        self.width.min(100.)
                    },
                    12.,
                    self.jaw + self.lift(),
                ),
            ));
            if self.round {
                out.push((
                    vec3(s * (self.width * 0.5 + 6.), 0., z),
                    vec3(12., 18., self.jaw),
                ))
            }
        }
        out
    }

    /// A radial T-slot shoe attaches each jaw to the C platter. Coordinates
    /// here are also used by the interference and coolant calculations.
    pub fn shoe(&(center, size): &(Vec3, Vec3)) -> (Vec3, Vec3) {
        let radial = center.truncate().normalize().extend(0.);
        let h = (size.z * 0.56).min(5.);
        let width = if center.x == 0. { size.x } else { size.y };
        let tangent = vec3(radial.y.abs(), radial.x.abs(), 0.);
        (
            center + radial * 14. - Vec3::Z * ((size.z - h) * 0.5),
            radial.abs() * 16. + tangent * width.min(18.) + Vec3::Z * h,
        )
    }
    pub fn workholding(&self) -> &'static str {
        if self.bonded && self.drive.full_tilt && self.drive.riser_26 {
            "增高粘接底板"
        } else if self.bonded {
            "粘接底板"
        } else if self.jaw <= 0. {
            "未夹持"
        } else if self.round {
            "四爪夹持"
        } else if self.parallels {
            "对夹与平行垫铁"
        } else {
            "双侧对夹"
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Point {
    pub pos: Vec3,
    pub a: f32,
    pub c: f32,
}
impl Point {
    pub fn lerp(self, end: Self, u: f32) -> Self {
        Self {
            // Avoid blending a constant Z with two rounded weights. A single
            // ulp on a flat floor can produce a non-manifold diagonal step.
            pos: if u == 1. {
                end.pos
            } else {
                self.pos + (end.pos - self.pos) * u
            },
            a: self.a + (end.a - self.a) * u,
            c: self.c + (end.c - self.c) * u,
        }
    }
    pub fn axis(self) -> Vec3 {
        // Cardinal directions must stay exact along the whole flute.
        fn rotation(degrees: f32) -> (f32, f32) {
            if degrees % 90. == 0. {
                [(0., 1.), (1., 0.), (0., -1.), (-1., 0.)]
                    [((degrees / 90.) as i32).rem_euclid(4) as usize]
            } else {
                degrees.to_radians().sin_cos()
            }
        }
        let (s, c) = rotation(self.a);
        let (sn, cs) = rotation(self.c);
        vec3(s * sn, s * cs, c)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Motion {
    pub from: Point,
    pub to: Point,
    pub line: usize,
    pub tool: usize,
    pub rpm: f32,
    pub start_rpm: f32,
    pub turns: f64,
    pub feed: f32,
    pub kind: u8,
    pub coolant: bool,
    pub start: f64,
    pub end: f64,
    len: f32,
    cap: f32,
    entry: f32,
    peak: f32,
    up: f32,
    down: f32,
}
impl Motion {
    pub fn spindle(&self, t: f64) -> (f32, f64) {
        let dt = (t - self.start).clamp(0., self.end - self.start);
        let r = self.start_rpm as f64;
        let rpm = if self.end > self.start {
            r + (self.rpm as f64 - r) * dt / (self.end - self.start)
        } else {
            self.rpm as f64
        };
        (rpm as f32, self.turns + (rpm + r) * dt / 120.)
    }
    pub(crate) fn path_rates(&self, t: f64, acc: f32) -> (f64, f64) {
        if self.len <= 0. {
            return (0., 0.);
        }
        let dt = (t - self.start).max(0.) as f32;
        let left = (self.end - t).max(0.) as f32;
        let (v, a) = if dt < self.up {
            (self.entry + acc * dt, acc)
        } else if left < self.down {
            (self.peak - acc * (self.down - left), -acc)
        } else {
            (self.peak, 0.)
        };
        (v as f64 / self.len as f64, a as f64 / self.len as f64)
    }
    pub fn sample(&self, t: f64, acc: f32) -> (Point, f32) {
        if self.len == 0. {
            return (self.from, 0.);
        }
        let dt = (t - self.start).clamp(0., self.end - self.start) as f32;
        let left = (self.end - t).max(0.) as f32;
        let (s, v) = if dt < self.up {
            (self.entry * dt + 0.5 * acc * dt * dt, self.entry + acc * dt)
        } else if left < self.down {
            let exit = self.peak - acc * self.down;
            (
                self.len - left * (exit + 0.5 * acc * left),
                exit + acc * left,
            )
        } else {
            (self.peak * dt - 0.5 * acc * self.up * self.up, self.peak)
        };
        (
            self.from.lerp(self.to, (s / self.len).clamp(0., 1.)),
            v * 60. * self.to.pos.distance(self.from.pos) / self.len,
        )
    }
}
#[derive(Debug)]
pub struct Program {
    pub(crate) end_line: usize,
    pub changes: Vec<crate::atc::Cycle>,
    pub magazine: Vec<usize>,
    pub pockets: usize,
    pub moves: Moves,
    pub flip: Option<usize>,
    pub total: f64,
    pub length: f64,
    pub rapid_length: f64,
    pub ended: bool,
}
/// Simulator-only refixturing block. Not a controller M-code.
pub const FLIP_X: u8 = 8;
/// Bound parser and additional machining against the same desktop job limits.
/// Interpolation precision and slew limits remain independent of capacity.
pub const MAX_PROGRAM_BYTES: usize = 32_000_000;
pub const MAX_PROGRAM_LINES: usize = 900_000;
pub const MAX_PROGRAM_MOVES: usize = 1_400_000;
impl Program {
    pub fn parse(code: &str, setup: &Setup) -> Result<Self, String> {
        Self::parse_bound(code, setup, MAX_PROGRAM_MOVES, None)
    }
    /// A refined replay can halve the angular increment. Keep the normal
    /// playback cap and admit up to twice the subdivisions offline only.
    pub(crate) fn refined(code: &str, setup: &Setup) -> Result<Self, String> {
        Self::parse_bound(code, setup, 2 * MAX_PROGRAM_MOVES, None)
    }
    pub(crate) fn segmented(code: &str, setup: &Setup) -> Result<Self, String> {
        Self::parse_bound(code, setup, MAX_PROGRAM_MOVES, Some(pages::PAGE))
    }
    pub(crate) fn parse_bound(
        code: &str,
        setup: &Setup,
        max_moves: usize,
        page: Option<usize>,
    ) -> Result<Self, String> {
        setup.validate()?;
        if code.len() > MAX_PROGRAM_BYTES {
            return Err(format!("程序超过 {} MB", MAX_PROGRAM_BYTES / 1_000_000));
        }
        let mut p = Parser {
            setup,
            max_moves,
            point: Point {
                pos: vec3(0., 0., 25.),
                ..Default::default()
            },
            selected: 0,
            tool: 0,
            unit: 1.,
            mode: 0,
            plane: 17,
            abs: true,
            abs_center: false,
            feed: 0.,
            rpm: 0.,
            direction: 0.,
            running: 0.,
            coolant: false,
            ended: false,
            line: 0,
            blocks: Moves::new(page),
            line_start: 0,
            magazine: vec![0],
            changes: vec![],
            initial_return: true,
            drill: None,
        };
        for (i, line) in code.trim_start_matches('\u{feff}').lines().enumerate() {
            p.line = i + 1;
            if p.blocks.segmented() {
                p.line_start = p.blocks.len();
            }
            if p.line > MAX_PROGRAM_LINES {
                return Err(format!("超过 {} 万行限制", MAX_PROGRAM_LINES / 10_000));
            }
            if line.trim() == "AXIS_FLIP_X" {
                if !setup.bonded
                    || p.running != 0.
                    || p.coolant
                    || p.point.pos.z < 20.
                    || p.point.a.abs() > 0.001
                    || p.point.c.abs() > 0.001
                    || p.drill.is_some()
                    || p.blocks.iter().any(|m| m.kind == FLIP_X)
                {
                    return Err(format!("第 {} 行：翻面仅限一次，需粘接底板、停主轴、关冷却、退出循环、A0 C0 且 Z ≥ 20",p.line));
                }
                p.push(p.point, FLIP_X, 30.)?;
                continue;
            }
            p.parse_line(line)
                .map_err(|s| format!("第 {} 行：{}", i + 1, s))?;
            if p.ended {
                p.coolant = false;
                p.ramp(0.)?;
                break;
            }
        }
        if p.blocks.is_empty() {
            return Err("程序没有运动或停留指令".into());
        }
        for i in 0..setup.tools.len() {
            if p.magazine.len() == setup.drive.pockets {
                break;
            }
            if !p.magazine.contains(&i) {
                p.magazine.push(i);
            }
        }
        let flip = p.blocks.iter().position(|m| m.kind == FLIP_X);
        let mut program = Self {
            end_line: p.line,
            changes: p.changes,
            magazine: p.magazine,
            pockets: setup.drive.pockets,
            flip,
            moves: p.blocks,
            total: 0.,
            length: 0.,
            rapid_length: 0.,
            ended: p.ended,
        };
        program.plan(setup);
        Ok(program)
    }
    // Forward/backward lookahead. Limit speed at corners and meet both end speeds.
    fn plan(&mut self, setup: &Setup) {
        let a = setup.accel;
        let n = self.moves.len();
        // Store the lookahead frontier in the pages themselves.
        // Use the translation of the real spindle and both rotary axes at a
        // junction. A straight TCP move can still reverse the moving table.
        let direction = |m: &Motion| {
            let da = (m.to.a - m.from.a) * 1.5;
            let dc = (m.to.c - m.from.c) * 1.5;
            let world = |p: Point| setup.fixture(p).transform_point3(p.pos);
            let delta = if da == 0. && dc == 0. {
                m.to.pos - m.from.pos
            } else {
                world(m.to) - world(m.from)
            };
            let rotary = Vec2::new(da, dc);
            let norm = (delta.length_squared() + rotary.length_squared())
                .sqrt()
                .max(1e-10);
            (delta / norm, rotary / norm)
        };
        for i in 1..n {
            let prev = &self.moves[i - 1];
            let cur = &self.moves[i];
            if prev.kind >= 4 || cur.kind >= 4 || prev.rpm != cur.rpm || prev.tool != cur.tool {
                continue;
            }
            let (d1, r1) = direction(prev);
            let (d2, r2) = direction(cur);
            if r1.x * r2.x < 0. || r1.y * r2.y < 0. {
                continue;
            }
            let cos = (d1.dot(d2) + r1.dot(r2)).clamp(-1., 1.);
            let corner = if cos > 0.99999 {
                f32::INFINITY
            } else if cos < 0.5 {
                0.
            } else {
                (a * 0.02 / (1. - ((1. + cos) * 0.5).sqrt())).sqrt()
            };
            self.moves[i].entry = prev
                .cap
                .min(cur.cap)
                .min(corner)
                .min((prev.entry.powi(2) + 2. * a * prev.len).sqrt());
        }
        let mut exit = 0_f32;
        for i in (0..n).rev() {
            let m = &mut self.moves[i];
            m.entry = m.entry.min((exit.powi(2) + 2. * a * m.len).sqrt());
            exit = m.entry;
        }
        let mut turns = 0.;
        for i in 0..n {
            let exit = if i + 1 < n {
                self.moves[i + 1].entry
            } else {
                0.
            };
            let m = &mut self.moves[i];
            m.start = self.total;
            m.turns = turns;
            if m.len > 0. {
                m.peak = m
                    .cap
                    .min((a * m.len + (m.entry * m.entry + exit * exit) * 0.5).sqrt());
                m.up = (m.peak - m.entry) / a;
                m.down = (m.peak - exit) / a;
                let coast =
                    (m.len - 0.5 * ((m.entry + m.peak) * m.up + (exit + m.peak) * m.down)).max(0.);
                let d = m.from.pos.distance(m.to.pos) as f64;
                self.length += d;
                if m.kind == 0 {
                    self.rapid_length += d
                }
                self.total += (m.up + m.down + coast / m.peak) as f64;
            } else {
                self.total += m.end;
            }
            m.end = self.total;
            turns = if m.kind == crate::atc::EXCHANGE {
                0.
            } else {
                m.spindle(self.total).1.rem_euclid(1.)
            };
        }
        for c in &mut self.changes {
            c.schedule(&self.moves);
        }
    }
}

pub(crate) fn words(line: &str) -> Result<Vec<(char, f32)>, String> {
    let bytes = line.as_bytes();
    let mut buf = [0u8; 256];
    let mut len = 0usize;
    let mut overflow: Option<Vec<u8>> = None;
    let mut comment = false;
    for &ch in bytes {
        match ch {
            b'(' if !comment => comment = true,
            b')' if comment => comment = false,
            b';' if !comment => break,
            b'(' | b')' => return Err("注释括号不匹配".into()),
            _ if comment || ch.is_ascii_whitespace() => (),
            _ if ch < 128 => {
                let up = ch.to_ascii_uppercase();
                if let Some(ref mut v) = overflow {
                    v.push(up);
                } else if len < buf.len() {
                    buf[len] = up;
                    len += 1;
                } else {
                    let mut v = Vec::with_capacity(bytes.len());
                    v.extend_from_slice(&buf);
                    v.push(up);
                    overflow = Some(v);
                }
            }
            _ => return Err("指令含非 ASCII 字符，请将说明放入括号注释".into()),
        }
    }
    if comment {
        return Err("注释未闭合".into());
    }
    let b: &[u8] = match &overflow {
        Some(v) => v.as_slice(),
        None => &buf[..len],
    };
    let mut out = Vec::with_capacity(6);
    if b == b"%" {
        return Ok(out);
    }
    let mut i = 0;
    while i < b.len() {
        let c = b[i] as char;
        if !c.is_ascii_uppercase() {
            let tail = std::str::from_utf8(&b[i..]).unwrap_or("");
            return Err(format!("无法解析 {tail}"));
        }
        i += 1;
        let j = i;
        if i < b.len() && (b[i] == b'-' || b[i] == b'+') {
            i += 1
        }
        while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') {
            i += 1
        }
        let s = unsafe { std::str::from_utf8_unchecked(&b[j..i]) };
        let v = s.parse::<f32>().map_err(|_| format!("{c} 后需要数值"))?;
        if !v.is_finite() || v.abs() > 10_000_000. {
            return Err(format!("{c} 数值越界"));
        }
        out.push((c, v));
        if out.len() > 64 {
            return Err("单行指令过多".into());
        }
    }
    Ok(out)
}
#[derive(Clone, Copy)]
struct Drill {
    z: f32,
    r: f32,
    initial: f32,
    q: f32,
    wait: f32,
}
struct Parser<'a> {
    max_moves: usize,
    changes: Vec<crate::atc::Cycle>,
    magazine: Vec<usize>,
    setup: &'a Setup,
    point: Point,
    selected: usize,
    tool: usize,
    unit: f32,
    mode: u8,
    plane: u8,
    abs: bool,
    abs_center: bool,
    feed: f32,
    rpm: f32,
    direction: f32,
    running: f32,
    coolant: bool,
    ended: bool,
    line: usize,
    blocks: Moves,
    line_start: usize,
    initial_return: bool,
    drill: Option<Drill>,
}
impl Parser<'_> {
    fn parse_line(&mut self, line: &str) -> Result<(), String> {
        let mut values = [None; 26];
        let mut groups = [false; 15];
        let mut change = false;
        let mut dwell = false;
        let mut new_motion = false;
        let mut spindle = None;
        for (k, v) in words(line)? {
            let idx = k as usize - 65;
            if k != 'G' && k != 'M' && values[idx].replace(v).is_some() {
                return Err(format!("{k} 重复"));
            }
            let group = match k {
                'G' => {
                    let n = (v * 10.).round() as i32;
                    if (v * 10. - n as f32).abs() > 0.0001 {
                        return Err(format!("不支持 G{v}"));
                    }
                    match n {
                        0 | 10 | 20 | 30 | 800 | 810 | 820 | 830 => {
                            self.mode = (n / 10) as u8;
                            new_motion = true;
                            0
                        }
                        40 => {
                            dwell = true;
                            1
                        }
                        170 | 180 | 190 => {
                            self.plane = (n / 10) as u8;
                            2
                        }
                        200 | 210 => {
                            let u = if n == 200 { 25.4 } else { 1. };
                            if self.unit != u {
                                self.feed = 0.
                            }
                            self.unit = u;
                            3
                        }
                        900 | 910 => {
                            self.abs = n == 900;
                            4
                        }
                        901 | 911 => {
                            self.abs_center = n == 901;
                            5
                        }
                        980 | 990 => {
                            self.initial_return = n == 980;
                            6
                        }
                        400 => 7,
                        490 => 8,
                        540 => 9,
                        940 => 10,
                        _ => return Err(format!("不支持 G{v}，已拒绝执行")),
                    }
                }
                'M' if v.fract() == 0. => match v as i32 {
                    2 | 30 => {
                        self.ended = true;
                        11
                    }
                    3..=5 => {
                        spindle = Some(match v as i32 {
                            3 => 1.,
                            4 => -1.,
                            _ => 0.,
                        });
                        12
                    }
                    6 => {
                        change = true;
                        13
                    }
                    7..=9 => {
                        self.coolant = v != 9.;
                        14
                    }
                    _ => return Err(format!("不支持 M{v}")),
                },
                'N' | 'O' if v.fract() == 0. && v >= 0. => continue,
                'X' | 'Y' | 'Z' | 'A' | 'C' | 'I' | 'J' | 'K' | 'R' | 'P' | 'Q' | 'F' | 'S'
                | 'T' => continue,
                _ => return Err(format!("不支持的字 {k}{v}")),
            };
            if std::mem::replace(&mut groups[group], true) {
                return Err("同一模态组存在冲突指令".into());
            }
        }
        let get = |k: char| values[k as usize - 65];
        if let Some(v) = get('T') {
            self.selected = self
                .setup
                .tools
                .iter()
                .position(|t| t.id as f32 == v)
                .ok_or_else(|| format!("刀具库没有 T{v}"))?;
        }
        if let Some(v) = get('F') {
            self.feed = v * self.unit;
            if !(0.01..=50000.).contains(&self.feed) {
                return Err("进给 F 超出范围".into());
            }
        }
        if let Some(v) = get('S') {
            if !(0.0..=40000.).contains(&v) {
                return Err("主轴 S 超出范围".into());
            }
            self.rpm = v;
        }
        let axis = "XYZAC".chars().any(|c| get(c).is_some());
        let center = "IJK".chars().any(|c| get(c).is_some());
        let radius = get('R').is_some();
        if change {
            if axis || dwell || center || radius || new_motion {
                return Err("换刀必须与运动分行".into());
            }
            if self.point.pos.z < 10. || self.point.a != 0. {
                return Err("换刀点需 A0 且 Z ≥ 10 mm".into());
            }
            let first = self.blocks.len();
            self.direction = 0.;
            self.coolant = false;
            self.ramp(0.)?;
            if self.selected != self.tool {
                use crate::atc::{EXCHANGE, SEAT_Z, STATION_X};
                let home = self.point;
                let stock_z = self.setup.height + self.setup.lift();
                let old = self.setup.tools[self.tool].length;
                let new = self.setup.tools[self.selected].length;
                if home.pos.z + stock_z + old.max(new) > crate::machine::GAUGE_LIMIT {
                    return Err("换刀后刀尖等高返回将超出滑枕行程".into());
                }
                // The rack is fixed in machine X, even on a rotated C table.
                // Travel above the blank, then dock at a common holder datum.
                let before = SEAT_Z - stock_z - old;
                let after = SEAT_Z - stock_z - new;
                self.z(before.max(home.pos.z), 0)?;
                let rot = home.c.to_radians();
                let mut dock = self.point;
                let x = self.setup.fixture(dock).transform_point3(dock.pos).x;
                dock.pos += vec3(rot.cos(), -rot.sin(), 0.) * (STATION_X - x);
                self.move_to(dock, 0)?;
                self.z(before, 0)?;
                if !self.magazine.contains(&self.selected) {
                    if self.magazine.len() >= self.setup.drive.pockets {
                        return Err(format!(
                            "圆盘刀库只有 {} 个刀位，本程序用刀超出容量，请分段装刀或扩展刀位",
                            self.setup.drive.pockets
                        ));
                    }
                    self.magazine.push(self.selected);
                }
                let mut cycle = crate::atc::Cycle::new(
                    self.line,
                    self.setup.drive.pockets,
                    &self.magazine,
                    self.tool,
                    self.selected,
                    first,
                    self.blocks.len(),
                );
                self.push(self.point, EXCHANGE, cycle.duration(self.setup))?;
                self.tool = self.selected;
                self.point.pos.z = after;
                self.z(after.max(home.pos.z), 0)?;
                let mut above = home;
                above.pos.z = self.point.pos.z;
                self.move_to(above, 0)?;
                self.move_to(home, 0)?;
                cycle.last = self.blocks.len() - 1;
                self.changes.push(cycle);
            }
        }
        if let Some(v) = spindle {
            self.direction = v
        }
        self.ramp(self.direction * self.rpm)?;
        if dwell {
            if axis || center || radius || new_motion || get('Q').is_some() {
                return Err("G4 仅支持 P 秒".into());
            }
            let sec = get('P').ok_or("G4 缺少 P")?;
            if !(0.001..=3600.).contains(&sec) {
                return Err("停留时间越界".into());
            }
            return self.push(self.point, 4, sec);
        }
        if !matches!(self.mode, 81..=83) {
            self.drill = None;
        }
        if get('P').is_some() && self.mode != 82 || get('Q').is_some() && self.mode != 83 {
            return Err("本指令不能带 P 或 Q".into());
        }
        if !(axis
            || center
            || radius
            || get('P').is_some()
            || get('Q').is_some()
            || new_motion && self.mode >= 81)
        {
            return Ok(());
        }
        let dest = |k, o, f| get(k).map_or(o, |v| v * f + if self.abs { 0. } else { o });
        let p = self.point;
        let u = self.unit;
        let end = Point {
            pos: vec3(
                dest('X', p.pos.x, u),
                dest('Y', p.pos.y, u),
                dest('Z', p.pos.z, u),
            ),
            a: dest('A', p.a, 1.),
            c: dest('C', p.c, 1.),
        };
        if end.pos.abs().max_element() > 5000. || end.c.abs() > 36000. || end.a.abs() > 180. {
            return Err("坐标超出解析范围".into());
        }
        match self.mode {
            0 | 1 if !center && !radius => self.move_to(end, self.mode),
            2 | 3 => self.arc(end, [get('I'), get('J'), get('K')], get('R')),
            81..=83 if !center && self.abs && self.plane == 17 && p.a == end.a && p.c == end.c => {
                let prev = self.drill;
                let d = Drill {
                    z: get('Z')
                        .map(|z| z * u)
                        .or(prev.map(|q| q.z))
                        .ok_or("钻孔缺少 Z")?,
                    r: get('R')
                        .map(|z| z * u)
                        .or(prev.map(|q| q.r))
                        .ok_or("钻孔缺少 R")?,
                    q: get('Q').map(|z| z * u).or(prev.map(|q| q.q)).unwrap_or(0.),
                    wait: get('P').or(prev.map(|q| q.wait)).unwrap_or(0.),
                    initial: prev.map_or(p.pos.z, |q| q.initial),
                };
                if d.r <= d.z
                    || d.r > 500.
                    || (self.mode == 83 && d.q < 0.01)
                    || (self.mode == 82 && !(0.001..=3600.).contains(&d.wait))
                {
                    return Err("钻孔循环需 R > Z，G83 需 Q，G82 需 P".into());
                }
                self.drill = Some(d);
                if p.pos.z < d.r {
                    self.z(d.r, 0)?
                }
                let mut xy = end;
                xy.pos.z = self.point.pos.z;
                self.move_to(xy, 0)?;
                self.z(d.r, 0)?;
                if self.mode == 83 {
                    let mut z = d.r - d.q;
                    while z > d.z + 0.0001 {
                        self.z(z, 1)?;
                        self.z(d.r, 0)?;
                        self.z((z + 0.5).min(d.r), 0)?;
                        z -= d.q;
                    }
                }
                self.z(d.z, 1)?;
                if self.mode == 82 {
                    self.push(self.point, 4, d.wait)?
                }
                self.z(
                    if self.initial_return {
                        d.initial.max(d.r)
                    } else {
                        d.r
                    },
                    0,
                )
            }
            80 => Err("G80 后请指定运动方式".into()),
            _ => Err("无效的圆弧参数，或钻孔循环未使用 G17 G90".into()),
        }
    }
    fn ramp(&mut self, goal: f32) -> Result<(), String> {
        if self.running != goal {
            let before = self.running;
            self.running = goal;
            self.push(
                self.point,
                7,
                (goal - before).abs() / self.setup.drive.rpm_per_second,
            )?;
            self.blocks.last_mut().unwrap().start_rpm = before;
        }
        Ok(())
    }
    fn z(&mut self, z: f32, kind: u8) -> Result<(), String> {
        let mut p = self.point;
        p.pos.z = z;
        self.move_to(p, kind)
    }
    fn arc(
        &mut self,
        end: Point,
        ijk: [Option<f32>; 3],
        radius: Option<f32>,
    ) -> Result<(), String> {
        let (i, j, k) = match self.plane {
            17 => (0, 1, 2),
            18 => (2, 0, 1),
            _ => (1, 2, 0),
        };
        let start = self.point;
        let xy = |p: Point| Vec2::new(p.pos[i], p.pos[j]);
        let p = xy(start);
        let q = xy(end);
        let delta = q - p;
        let sign = if self.mode == 2 { -1. } else { 1. };
        let center = if let Some(r) = radius {
            if ijk.iter().any(Option::is_some) || delta.length() < 1e-5 {
                return Err("R 圆弧不能整圆或混用 IJK".into());
            }
            let h2 = (r * self.unit).powi(2) - delta.length_squared() * 0.25;
            if h2 < -0.0001 {
                return Err("圆弧半径小于弦长的一半".into());
            }
            (p + q) * 0.5 + delta.normalize().perp() * h2.max(0.).sqrt() * sign * r.signum()
        } else {
            if ijk[k].is_some()
                || ijk[i].is_none() && ijk[j].is_none()
                || self.abs_center && (ijk[i].is_none() || ijk[j].is_none())
            {
                return Err("圆心地址与当前平面不匹配".into());
            }
            Vec2::new(ijk[i].unwrap_or(0.), ijk[j].unwrap_or(0.)) * self.unit
                + if self.abs_center { Vec2::ZERO } else { p }
        };
        let r = p.distance(center);
        if !(0.001..=10000.).contains(&r) || (q.distance(center) - r).abs() > 0.01 {
            return Err("圆弧起止半径不一致或超限".into());
        }
        let angle = (p - center).to_angle();
        let mut sweep = (((q - center).to_angle() - angle) * sign).rem_euclid(TAU);
        if delta.length() < 1e-6 {
            sweep = TAU
        }
        let tol = (self.setup.pitch * 0.06).min(if self.setup.precise_arcs {
            0.00001
        } else {
            0.01
        });
        // atan/asin form avoids subtractive cancellation for small chord heights.
        let angle_step = 4.
            * (f64::from(tol) / (2. * f64::from(r)))
                .clamp(0., 1.)
                .sqrt()
                .asin();
        let count = (f64::from(sweep) / angle_step.min(0.22)).ceil().max(1.) as usize;
        if count > 100000 {
            return Err("圆弧细分超限".into());
        }
        for n in 1..=count {
            let t = n as f32 / count as f32;
            let mut b = start.lerp(end, t);
            let a = center + Vec2::from_angle(angle + t * sign * sweep) * r;
            b.pos[i] = a.x;
            b.pos[j] = a.y;
            let start_index = self.blocks.len();
            self.move_to(if n == count { end } else { b }, self.mode)?;
            // Limit centripetal acceleration independently from the linear ramps.
            let radial_cap = (r * self.setup.accel).sqrt();
            for index in start_index..self.blocks.len() {
                let m = &mut self.blocks[index];
                let delta = m.to.pos - m.from.pos;
                let planar = delta[i].hypot(delta[j]);
                if planar > 0. {
                    m.cap = m.cap.min(radial_cap * m.len / planar);
                }
            }
        }
        Ok(())
    }
    fn move_to(&mut self, end: Point, kind: u8) -> Result<(), String> {
        if kind != 0 && self.feed <= 0. {
            return Err("切削进给缺少 F".into());
        }
        let from = self.point;
        let turn = (end.a - from.a).abs() + (end.c - from.c).abs();
        let dist = end.pos.distance(from.pos);
        if dist < 1e-6 && turn < 1e-6 {
            return Ok(());
        }
        let tool = &self.setup.tools[self.tool];
        if tool.profile != Profile::Standard && !tool.is_micro() && (from.a != 0. || end.a != 0.) {
            return Err("钻头、V 刀及圆鼻刀目前要求 A 轴为零".into());
        }
        let tilt = (end.a - from.a).abs()
            + (end.c - from.c).abs() * from.a.abs().max(end.a.abs()).to_radians().sin().abs();
        // Keep tip/axis interpolation independent of the parent stock pitch.
        let angular_pitch = if tool.is_micro() && kind != 0 && from.pos.z.min(end.pos.z) < 0. {
            0.025
        } else {
            self.setup.pitch
        };
        let angular_step = (angular_pitch / tool.length).to_degrees().clamp(0.035, 0.3);
        let n = (dist / tool.diameter.max(4.))
            .max(tilt / angular_step)
            .max(turn / 1.)
            .ceil()
            .max(1.) as usize;
        if n > self
            .max_moves
            .saturating_sub(self.blocks.len() - self.line_start)
        {
            return Err(format!(
                "细分后超过 {} 万运动段，请分段加载",
                self.max_moves / 10_000
            ));
        }
        for i in 1..=n {
            self.push(
                if i == n {
                    end
                } else {
                    from.lerp(end, i as f32 / n as f32)
                },
                kind,
                0.,
            )?
        }
        Ok(())
    }
    fn push(&mut self, to: Point, kind: u8, wait: f32) -> Result<(), String> {
        let from = self.point;
        let distance = to.pos.distance(from.pos);
        let angle = (to.a - from.a).abs().max((to.c - from.c).abs());
        // Work-coordinate feed and machine-axis limits are both binding in TCP mode.
        let world = |p: Point| self.setup.fixture(p).transform_point3(p.pos);
        let world_travel = if angle > 0. {
            world(from).distance(world(to))
        } else {
            distance
        };
        let len = distance.max(angle * 1.5).max(world_travel);
        let feed = if kind == 0 {
            self.setup.rapid
        } else {
            self.feed
        };
        let sec = (distance * 60. / feed.max(0.01))
            .max(world_travel * 60. / self.setup.rapid)
            .max((to.a - from.a).abs() / self.setup.drive.a_deg_s)
            .max((to.c - from.c).abs() / self.setup.drive.c_deg_s)
            .max(if distance == 0. {
                angle * 60. / feed.max(0.01)
            } else {
                0.
            });
        if self.blocks.len() - self.line_start >= self.max_moves {
            return Err("程序运动段过多".into());
        }
        if len > 0. || wait > 0. {
            self.blocks.push(Motion {
                from,
                to,
                line: self.line,
                kind,
                rpm: self.running,
                start_rpm: self.running,
                turns: 0.,
                tool: self.tool,
                feed,
                coolant: self.coolant,
                start: 0.,
                end: wait as f64,
                len,
                cap: len / sec.max(0.0000001),
                entry: 0.,
                peak: 0.,
                up: 0.,
                down: 0.,
            })?;
        }
        self.point = to;
        Ok(())
    }
}
