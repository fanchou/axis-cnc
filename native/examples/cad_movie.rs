//! Capture the five complete jobs from the live renderer with per-tool time
//! compression. Run with --titles first to emit a matching ASS subtitle track.
use cnc_engine::{
    cad, parts,
    program::{Profile, Tool},
    Renderer,
};
use std::io::{self, Write};
const FPS: usize = 30;
const RUN: usize = 198;
const FINISHED: usize = 246;
const LENGTH: usize = 306;
const W: u32 = 1536;
const H: u32 = 960;
fn tool(t: &Tool) -> String {
    let kind = match t.profile {
        Profile::Drill => format!("麻花钻  {}°", t.angle),
        Profile::V => format!("V 形刀  {}°    平尖 {} mm", t.angle, t.tip),
        Profile::Bull => format!("圆鼻铣刀  R{}", t.corner),
        Profile::Standard if t.ball => format!("球头铣刀  R{}", t.diameter / 2.),
        _ => "平底立铣刀".to_owned(),
    };
    format!("T{:02}    Ø{}    {kind}", t.id, t.diameter)
}
fn captions() {
    println!(
        r#"[Script Info]
ScriptType: v4.00+
PlayResX: 1536
PlayResY: 960
ScaledBorderAndShadow: yes
[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
Style: Name,Microsoft YaHei,34,&H00FCF6F4,&H00FFFFFF,&H00161311,&H00000000,-1,0,0,0,100,100,1,0,1,0,0,7,42,42,23,1
Style: Note,Microsoft YaHei,23,&H00CBC1B8,&H00FFFFFF,&H00161311,&H00000000,0,0,0,0,100,100,1,0,1,0,0,9,42,42,31,1
Style: Tool,Microsoft YaHei,29,&H00FAF1EB,&H00FFFFFF,&H00161311,&H00000000,-1,0,0,0,100,100,1,0,1,0,0,1,42,42,25,1
Style: Tag,Microsoft YaHei,26,&H005778FF,&H00FFFFFF,&H00161311,&H00000000,-1,0,0,0,100,100,1,0,1,0,0,3,42,42,26,1
[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text"#
    );
    let stamp = |frame: usize| {
        let t = (frame * 100 + FPS / 2) / FPS;
        format!("0:{:02}:{:02}.{:02}", t / 6000, t / 100 % 60, t % 100)
    };
    for i in cad::design_ids() {
        let at = |f| stamp((i - cad::FIRST) * LENGTH + f);
        let say = |a: usize, b: usize, style: &str, text: &str| {
            println!("Dialogue: 0,{},{},{style},,0,0,0,,{text}", at(a), at(b))
        };
        let (s, _) = cad::plan(i);
        say(
            0,
            LENGTH,
            "Name",
            &format!("{:02}    /    {}", i - cad::FIRST + 1, parts::CATALOG[i].1),
        );
        say(
            0,
            LENGTH,
            "Note",
            "AXIS    /    CAD 试切     ·     离线仿真",
        );
        for (k, t) in s.tools.iter().enumerate() {
            say(
                k * RUN / s.tools.len(),
                (k + 1) * RUN / s.tools.len(),
                "Tool",
                &tool(t),
            );
        }
        say(0, RUN, "Tag", "按工序变速回放");
        say(RUN, FINISHED, "Tool", parts::CATALOG[i].4);
        say(RUN, FINISHED, "Tag", "仿真成品");
        say(
            FINISHED,
            LENGTH,
            "Tool",
            &format!("错刀对照    /    {}", cad::control(i).unwrap().2),
        );
        say(
            FINISHED,
            LENGTH,
            "Tag",
            r"{\c&HFF985C&}蓝色过切     {\c&H7ED853&}绿色接近目标     {\c&H4569FF&}红色欠切",
        );
    }
}
fn main() {
    if std::env::args().any(|a| a == "--titles") {
        captions();
        return;
    }
    let mut r = Renderer::new().expect("wgpu");
    let mut stdout = io::BufWriter::new(io::stdout().lock());
    let stills = std::env::args().any(|a| a == "--stills");
    for i in cad::design_ids() {
        r.command(&serde_json::json!({"op":"example","id":i}))
            .unwrap();
        let p = &r.sim.program;
        let windows: Vec<_> = (0..r.sim.setup.tools.len())
            .map(|k| {
                let mut cuts = p
                    .moves
                    .iter()
                    .filter(|m| (1..=3).contains(&m.kind) && m.tool == k);
                let a = cuts.next().unwrap();
                (a.start - 0.32, cuts.next_back().unwrap_or(a).end + 0.28)
            })
            .collect();
        let end = p.total;
        for j in 0..LENGTH {
            if stills && ![30, 110, 179, 225, FINISHED].contains(&j) {
                continue;
            }
            let (t, yaw, el, zoom, flags) = if j < RUN {
                let k = ((j + 1) * windows.len() - 1) / RUN;
                let offset = k * RUN / windows.len();
                let u = (j - offset) as f64 / ((k + 1) * RUN / windows.len() - offset) as f64;
                let (a, b) = windows[k];
                let t = a + (b - a) * u;
                let f = j as f32 / RUN as f32;
                (
                    t,
                    0.64 - 0.94 * f,
                    0.65 + 0.27 * (f * std::f32::consts::PI).sin(),
                    1.25 + 0.08 * f,
                    4,
                )
            } else if j < FINISHED {
                let f = (j - RUN) as f32 / (FINISHED - RUN) as f32;
                (end, 0.67 - 0.35 * f, 0.76 + 0.22 * f, 1.23, 32)
            } else {
                if j == FINISHED {
                    r.command(&serde_json::json!({"op":"example","id":i,"control":true}))
                        .unwrap();
                    r.command(&serde_json::json!({"op":"verify"})).unwrap();
                }
                let u = (j - FINISHED) as f32 / (LENGTH - FINISHED) as f32;
                (end, 0.32 - 0.25 * u, 0.98 + 0.58 * u, 1.21, 40)
            };
            let pixels = r.render(W, H, t, yaw, el, zoom, flags);
            stdout.write_all(&pixels[..(W * H * 4) as usize]).unwrap();
            assert!(r.sim.blocked.is_none());
        }
    }
}
