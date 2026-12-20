//! Example programs compile through exactly the same interpreter and collision path as user files.
use crate::program::Setup;
use std::fmt::Write;

mod showcase;

/// slug, Chinese title, operation, expected diagnostic, purpose.
pub const CATALOG: [(&str, &str, &str, &str, &str); 26] = [
    (
        "rotor",
        "离心叶轮",
        "五轴联动",
        "clear",
        "螺旋开孔、轮毂分层、九组叶道和球刀联动精修",
    ),
    (
        "valve",
        "液压阀板",
        "口袋铣削",
        "clear",
        "方坯腔体、沉孔和四孔啄钻",
    ),
    (
        "rapid-stop",
        "快移撞料",
        "碰撞测试",
        "collision",
        "G0 斜向穿过毛坯顶面，应在第 3 行停止",
    ),
    (
        "helix",
        "螺旋槽与钻孔",
        "螺旋插补",
        "clear",
        "整圆螺旋和 G98 返回初始面",
    ),
    (
        "flange",
        "法兰盘",
        "孔系加工",
        "clear",
        "阶梯沉台、等分孔系、G82 孔底停留和 G99 返回",
    ),
    (
        "saddle",
        "双曲鞍面",
        "球刀曲面",
        "clear",
        "双向栅格扫掠，保留刀具行距产生的残余波纹",
    ),
    (
        "indexed",
        "斜孔分度盘",
        "定轴五面",
        "clear",
        "A 轴摆动与 C 轴分度，沿倾斜主轴进退刀",
    ),
    (
        "fins",
        "薄壁散热器",
        "薄壁开槽",
        "clear",
        "分层交替进给，多条窄槽与连续薄壁",
    ),
    (
        "channels",
        "十字圆底槽",
        "跨平面圆弧",
        "clear",
        "G18 与 G19 两个竖直平面内的圆弧",
    ),
    (
        "inch",
        "英制铭牌",
        "增量雕刻",
        "clear",
        "英制指令、相对坐标和小径球刀",
    ),
    (
        "standard",
        "标准直槽",
        "计量试件",
        "clear",
        "24 mm 中心距、直径 6 mm、深 3 mm，可核对解析体积",
    ),
    (
        "overload",
        "主轴超载",
        "负载测试",
        "overload",
        "降低仿真驱动额定值，检查功率和扭矩报警",
    ),
    (
        "jaw",
        "夹爪碰撞",
        "碰撞测试",
        "collision",
        "沿毛坯侧面下刀，验证夹爪保护包络",
    ),
    (
        "shank",
        "刀杆干涉",
        "碰撞测试",
        "collision",
        "短刃深切，应在刀杆进入余料前停止",
    ),
    (
        "travel",
        "摆角超限",
        "行程测试",
        "collision",
        "A 轴指令超过 40° 摆角限制",
    ),
    (
        "loose",
        "环切脱料",
        "装夹测试",
        "loose",
        "贯通槽使芯料与外围失去连接，检查装夹风险",
    ),
    (
        "jig",
        "快换定位板",
        "CAD · 通孔",
        "clear",
        "平行垫铁让刀，四孔啄钻、沉台、双宽度键槽",
    ),
    (
        "vee",
        "双角度光轴定位座",
        "CAD · V 刀",
        "clear",
        "90° 锐尖沉头和定位槽，60° 平尖 V 槽对照",
    ),
    (
        "cradle",
        "三规格管路托座",
        "CAD · 球刀",
        "clear",
        "三把球刀逐层铣出 R3、R4、R6 托槽，钻通销孔",
    ),
    (
        "seal",
        "液压缸密封端盖",
        "CAD · 圆鼻刀",
        "clear",
        "径向分层清腔，六等分平底孔，R1 环形槽底",
    ),
    (
        "manifold",
        "双腔分配块",
        "CAD · 盲孔",
        "clear",
        "双腔连通、118° 钻尖深度补偿、孔口 45° 倒角",
    ),
    (
        "cam-track",
        "空间凸轮槽盘",
        "五轴联动",
        "clear",
        "球刀沿变半径曲线分层加工，双转轴连续插补并补偿刀尖位置",
    ),
    (
        "spiral-shaft",
        "跨肩螺旋轴",
        "CAD · 连续五轴",
        "clear",
        "黄铜圆料分层铣出四级轴肩和六孔法兰，两条螺旋槽从端面绕入轴身",
    ),
    (
        "barrel-cam",
        "双波鼓形凸轮",
        "CAD · 连续五轴",
        "clear",
        "铝合金轮毂、双排安装孔和沉台，球刀沿鼓面连续铣出两条闭合波形槽",
    ),
    (
        "fluted-crown",
        "六瓣弧槽冠轮",
        "CAD · 连续五轴",
        "clear",
        "由整块黄铜铣出六片曲叶、轮毂和孔组，逐瓣从顶面翻到外缘切出弧槽",
    ),
    (
        "twist-blisk",
        "十二叶整体涡轮盘",
        "CAD · 双面五轴",
        "clear",
        "整坯先铣背部轴颈，翻面后加工轮毂和八个沉孔，再沿叶片两侧联动铣出十二条贯通流道",
    ),
];
pub fn rotary_reference(id: usize) -> Option<&'static [u8]> {
    match id {
        22 => Some(include_bytes!("../../cad/models/spiral-shaft/target.stl")),
        23 => Some(include_bytes!("../../cad/models/barrel-cam/target.stl")),
        24 => Some(include_bytes!("../../cad/models/fluted-crown/target.stl")),
        25 => Some(include_bytes!("../../cad/models/twist-blisk/target.stl")),
        _ => None,
    }
}

pub fn example(id: usize) -> (Setup, String) {
    if (22..=25).contains(&id) {
        return showcase::program(id);
    }
    if id == 21 {
        return cam_track();
    }
    if crate::cad::design(id).is_some() {
        return crate::cad::plan(id);
    }
    let mut s = Setup::default();
    let code=match id {
        0=>{s.tools[0].diameter=8.;s.tools[1].diameter=5.;rotor()}
        1=>{s.width=138.;s.depth=92.;s.round=false;s.height=24.;bracket()}
        2=>"(校验测试：第三行快移撞料)\nG21 G90 G17\nG0 X20 Z-10\nM30".into(),
        3=>"(整圆螺旋与钻孔循环)\nG21 G90 G17 G94\nT1 M6\nS6500 M3\nG0 X18 Z3\nG1 Z0 F300\nG3 I-18 J0 Z-3 F1100\nG3 I-18 J0 Z-6\nG3 I-18 J0\nG0 Z12\nG98 G83 X35 Y0 Z-16 R3 Q4 F300\nX0 Y35\nX-35 Y0\nX0 Y-35\nG80\nG0 Z25\nM5\nM30".into(),
        4..=10=>machined(id,&mut s),
        11=>{s.drive.power_kw=0.18;s.drive.torque_nm=0.32;
            "(驱动限值测试)\nG21 G90 G17\nS2200 M3\nG0 X-35 Z2\nG1 Z-9 F300\nX35 F1200\nG0 Z20\nM5 M30".into()}
        12=>"(夹爪干涉)\nG21 G90\nG0 X68\nZ-28\nM30".into(),
        13=>{s.tools[0].flute=7.;"(刀杆保护)\nG21 G90\nS3000 M3\nG1 Z-16 F180\nM30".into()}
        14=>"(摆角限位)\nG21 G90\nG0 A55 C30\nM30".into(),
        15=>{s.width=72.;s.depth=72.;s.height=6.;s.jaw=2.;s.tools[0].diameter=5.;
          "(环切芯料装夹检查)\nG21 G17 G90\nM3 S4500\nG0 X16 Z3\nG1 Z-3 F120\nG3 I-16 J0 F550\nG1 Z-6 F120\nG3 I-16 J0 F550\nG0 Z15\nM5 M30".into()}
        _=>panic!("invalid example id"),
    };
    (s, code)
}

// Offset the spherical centre along the LOCAL cutter axis on every block.
// The G54 points are tool tips, including through the changing tilt.
fn cam_track() -> (Setup, String) {
    use crate::program::Point;
    use glam::vec3;
    let mut setup = Setup {
        width: 156.,
        depth: 156.,
        height: 36.,
        pitch: 0.25,
        ..Setup::default()
    };
    let t = &mut setup.tools[1];
    t.diameter = 8.;
    t.length = 48.;
    let r = t.diameter / 2.;
    // T1 starts in the spindle. The opening M6 physically takes T2 from the rack.
    let mut nc = String::from(
        "(空间凸轮槽盘 · Ø156 × 36 · 五轴球心补偿)\nG21 G17 G90 G94\nT2 M6\nS9800 M3\nM8\n",
    );
    for (turn, (lane, depth)) in [(0., 2.2), (0., 4.5), (-2., 4.5), (2., 4.5)]
        .into_iter()
        .enumerate()
    {
        writeln!(nc, "(径向偏移 {lane} · 深度 {depth})").unwrap();
        for i in 0..=720 {
            let deg = i as f32 * 0.5;
            let q = deg.to_radians();
            let az = 360. * turn as f32 + deg + 15. * (2. * q).cos();
            let tilt = 23. + 11. * (2. * q + 0.32).sin();
            let radius = 50. + lane + 9. * (3. * q).sin();
            let (sn, cs) = q.sin_cos();
            let level = depth * (1. + 0.30 * (3. * q).cos());
            let mut p = Point {
                a: tilt,
                c: az,
                pos: vec3(sn * radius, cs * radius, r - level),
            };
            p.pos -= p.axis() * r;
            let line = |p: Point| {
                format!(
                    "X{:.4} Y{:.4} Z{:.4} A{:.4} C{:.4}",
                    p.pos.x, p.pos.y, p.pos.z, p.a, p.c
                )
            };
            if i == 0 {
                if turn == 0 {
                    writeln!(nc, "G0 X0 Y0 Z28 A{tilt:.4} C{az:.4}").unwrap();
                }
                let entry = Point {
                    pos: p.pos + p.axis() * 15.,
                    ..p
                };
                writeln!(nc, "G0 {}\nG1 {} F180", line(entry), line(p)).unwrap();
            } else {
                writeln!(nc, "G1 {} F740", line(p)).unwrap();
            }
            if i == 720 {
                let end = Point {
                    pos: p.pos + p.axis() * 15.,
                    ..p
                };
                writeln!(nc, "G0 {}", line(end)).unwrap();
            }
        }
    }
    nc.push_str("G0 X0 Y0 Z28\nG0 A0 C1440\nM9 M5\nM30");
    (setup, nc)
}

fn machined(id: usize, s: &mut Setup) -> String {
    let mut g = format!("({})\nG21 G90 G17 G94\n", CATALOG[id].1);
    let rectangular = |s: &mut Setup, w, d, h| {
        s.width = w;
        s.depth = d;
        s.round = false;
        s.height = h;
        s.jaw = 4.;
        s.pitch = 0.15;
    };
    match id {
        4 => {
            s.height = 20.;
            s.tools[0].diameter = 8.;
            g.push_str("M3 S7500\nG0 X0 Z2\nG1 Z-5 F220\n");
            for i in 1..=7 {
                let r = i * 4;
                writeln!(g, "G1 X{r} F1100\nG3 I-{r} J0").unwrap();
            }
            g.push_str("G0 Z8\n");
            for j in 0..12 {
                let a = j as f32 * std::f32::consts::TAU / 12.;
                writeln!(
                    g,
                    "{}X{:.4} Y{:.4} {}",
                    if j == 0 { "G99 G82 " } else { "" },
                    46. * a.cos(),
                    46. * a.sin(),
                    if j == 0 { "Z-12 R2 P0.25 F300" } else { "" }
                )
                .unwrap();
            }
            g.push_str("G80\n");
        }
        5 => {
            rectangular(s, 88., 66., 22.);
            g.push_str("T2 M6\nS11800 M3\nM7\n");
            for i in 0..=84 {
                let y = -28. + i as f32 * 56. / 84.;
                let sign = if i % 2 == 0 { 1. } else { -1. };
                writeln!(g, "G0 X{:.2} Y{y:.4} Z3", -38. * sign).unwrap();
                for j in 0..=88 {
                    let x = sign * (-38. + 76. * j as f32 / 88.);
                    let z = -6.5 + 3.7 * (x / 38.).powi(2) - 3.4 * (y / 28.).powi(2);
                    writeln!(g, "G1 X{x:.4} Z{z:.4} F{}", if j == 0 { 240 } else { 1600 }).unwrap();
                }
                g.push_str("G0 Z3\n");
            }
        }
        6 => {
            s.tools[0].diameter = 7.;
            g.push_str("M3 S6200\nG0 Z5\nG1 Z-14 F230\nG0 Z16\n");
            for j in 0..8 {
                let c = j as f32 * 45.;
                let (sn, cs) = c.to_radians().sin_cos();
                writeln!(g, "G0 X0 Y0 Z16\nG0 A28 C{c}").unwrap();
                for (z, mode) in [(4., "G0"), (-14., "G1"), (4., "G1"), (16., "G0")] {
                    let r = 33. + z * 28f32.to_radians().tan();
                    writeln!(g, "{mode} X{:.5} Y{:.5} Z{z} F230", r * sn, r * cs).unwrap();
                }
            }
            g.push_str("G0 X0 Y0\nG0 A0 C0\n");
        }
        7 => {
            rectangular(s, 104., 72., 22.);
            s.tools[0].diameter = 4.;
            g.push_str("M3 S11500\n");
            for n in 1..=4 {
                for i in -5..=5 {
                    let x = if i % 2 == 0 { 56 } else { -56 };
                    writeln!(
                        g,
                        "G0 X{x} Y{} Z3\nG1 Z-{} F250\nG1 X{} F1150\nG0 Z3",
                        i * 6,
                        n * 3,
                        -x
                    )
                    .unwrap();
                }
            }
        }
        8 => {
            rectangular(s, 78., 78., 25.);
            g.push_str("T2 M6\nM3 S8800\n");
            for (plane, axis, off) in [(18, "X", "I"), (19, "Y", "J")] {
                for r in [5, 10, 15] {
                    let arc = if plane == 18 { "G2" } else { "G3" };
                    writeln!(g,"G0 X0 Y0 Z5\nG{plane} G0 {axis}-{r}\nG1 Z0 F180\n{arc} {axis}{r} {off}{r} K0 F420\nG0 Z5").unwrap();
                }
            }
        }
        9 => {
            rectangular(s, 96., 40., 10.);
            s.tools[1].diameter = 2.;
            g.push_str("G20 G90\nT2 M6\nM3 S14000\n");
            for line in [
                vec![(-1.4, -0.4), (-1.1, 0.4), (-0.8, -0.4)],
                vec![(-1.25, 0.), (-0.95, 0.)],
                vec![(-0.6, -0.4), (0., 0.4)],
                vec![(-0.6, 0.4), (0., -0.4)],
                vec![(0.32, -0.4), (0.32, 0.4)],
                vec![
                    (1.32, 0.4),
                    (0.7, 0.4),
                    (0.7, 0.),
                    (1.32, 0.),
                    (1.32, -0.4),
                    (0.7, -0.4),
                ],
            ] {
                writeln!(
                    g,
                    "G90 G0 X{} Y{} Z0.1\nG1 Z-0.028 F4\nG91",
                    line[0].0, line[0].1
                )
                .unwrap();
                for pair in line.windows(2) {
                    writeln!(
                        g,
                        "G1 X{:.5} Y{:.5} F18",
                        pair[1].0 - pair[0].0,
                        pair[1].1 - pair[0].1
                    )
                    .unwrap();
                }
                g.push_str("G90 G0 Z0.1\n");
            }
            g.push_str("G21\n");
        }
        _ => {
            rectangular(s, 42., 24., 12.);
            s.pitch = 0.1;
            s.tools[0].diameter = 6.;
            g.push_str("M3 S4800\nG0 X-12 Z2\nG1 Z-3 F200\nG1 X12 F600\nG0 Z5\n");
        }
    }
    g.push_str("G0 Z25\nM9 M5\nM30");
    g
}
fn bracket() -> String {
    let mut g = String::from("(阀板 · 138 × 92 × 24)\nG21 G90 G17 G94\nT1 M6\nS8000 M3\nM8\n");
    for z in [-3, -6, -9] {
        writeln!(g, "G0 X-32 Y-19\nG0 Z2\nG1 Z{z} F250").unwrap();
        for row in 0..=10 {
            writeln!(
                g,
                "G1 Y{} F1200\nX{}",
                -19. + 3.8 * row as f32,
                if row % 2 == 0 { 32 } else { -32 }
            )
            .unwrap();
        }
        writeln!(g, "G1 X-32\nY-19\nG0 Z8").unwrap();
    }
    g.push_str("G0 X0 Y0 Z12\nG1 Z-10 F350\n");
    for r in [4, 8, 12] {
        writeln!(g, "G1 X{r} F900\nG3 I-{r} J0").unwrap();
    }
    g.push_str(
        "G0 Z10\nG98 G83 X-53 Y-32 Z-18 R2 Q5 F240\nX53\nY32\nX-53\nG80\nG0 Z25\nM9 M5\nM30",
    );
    g
}
fn rotor() -> String {
    // Five axial stepdowns. Vary the number of lanes with radius to maintain web thickness.
    let mut g=String::from("(离心叶轮 · Ø124 × 32 · 工件顶面中心 G54)\nG21 G17 G90 G94\nT1 M6\nM3 S9600\nM8\nG0 X5 Y0 Z2\nG1 Z0 F250\n");
    for z in 1..=6 {
        writeln!(g, "G3 I-5 J0 Z-{} F850", z * 3).unwrap();
    }
    g.push_str("G3 I-5 J0\nG1 X0 F400\nG0 Z14\n");
    // Cut the tapered crown with concentric cutter-centre paths, working inward.
    for layer in 1..=3 {
        g.push_str("(轮毂轮廓)\nG0 X69 Y0\n");
        let n = if layer == 3 { 30 } else { 11 };
        for k in 0..=n {
            let r = 65. - 43. * k as f32 / n as f32;
            let z = -12. * (r - 22.) / 43. * layer as f32 / 3.;
            writeln!(g, "G1 X{r:.3} Z{z:.3} F780\nG3 I-{r:.3} J0 F2100").unwrap();
        }
        g.push_str("G0 Z12\n");
    }
    let count = 9;
    let step = std::f32::consts::TAU / count as f32;
    for finish in [false, true] {
        if finish {
            g.push_str("G0 Z25 A0 C0\nM5\nT2 M6\nS14500 M3\n")
        }
        for index in 0..count {
            let c = -360. * index as f32 / count as f32;
            writeln!(g, "(叶道 {})\nG0 A0 C{c:.3} Z14", index + 1).unwrap();
            let rows = if finish { 2 } else { 5 };
            let levels = if finish { 1 } else { 5 };
            for level in 1..=levels {
                for row in 0..=rows {
                    if finish && row == 1 {
                        continue;
                    }
                    let lane = row as f32 / rows as f32 - 0.5;
                    let point = |u: f32| {
                        let r = 21. + 47. * u;
                        let twist = -0.98 * u + 0.18 * u * u;
                        let half = if finish { 4.4 } else { 6.35 };
                        let angle = step * index as f32 + twist + lane * (step - 2. * half / r);
                        let crown = -12. * u;
                        let z = crown
                            + (-(4. + 17. * (1. - (1. - u).powi(2))) - crown)
                                * (level as f32 / levels as f32);
                        let a = if finish { lane * 8. * u } else { 0. };
                        let c = c + if finish { 6. * u } else { 0. };
                        format!(
                            "X{:.3} Y{:.3} Z{z:.3} A{a:.3} C{c:.3}",
                            r * angle.cos(),
                            r * angle.sin()
                        )
                    };
                    let entry = point(1.);
                    let xy = entry.split(" Z").next().unwrap();
                    writeln!(g, "G0 {xy} Z6\nG1 {entry} F900").unwrap();
                    for k in (0..30).rev() {
                        writeln!(
                            g,
                            "G1 {} F{}",
                            point(k as f32 / 30.),
                            if finish { 1050 } else { 1750 }
                        )
                        .unwrap();
                    }
                    g.push_str("G0 Z6\n");
                }
            }
        }
    }
    g.push_str("G0 Z25 A0\nG0 X0 Y0\nM9 M5\nM30");
    g
}
