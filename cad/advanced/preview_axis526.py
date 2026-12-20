"""Render the complete double-sided blisk cycle, with time compression and live axis telemetry."""
import FreeCAD
import shutil
import subprocess
import tempfile
import math
from pathlib import Path
from verify_axis526 import finish_camera, CAMERA, EXAMPLES, DLL, OUT, Replay, digest, frame, json_save

W, H, FPS = 1280, 720, 30
FFMPEG = shutil.which("ffmpeg")
STYLES = """[Script Info]
ScriptType: v4.00+
PlayResX: 1280
PlayResY: 720
ScaledBorderAndShadow: yes
[V4+ Styles]
Format: Name,Fontname,Fontsize,PrimaryColour,SecondaryColour,OutlineColour,BackColour,Bold,Italic,Underline,StrikeOut,ScaleX,ScaleY,Spacing,Angle,BorderStyle,Outline,Shadow,Alignment,MarginL,MarginR,MarginV,Encoding
Style: title,Microsoft YaHei,26,&H00FFFFFF,&H00FFFFFF,&H00000000,&H00000000,-1,0,0,0,100,100,1,0,1,0,0,7,49,20,44,1
Style: data,Consolas,24,&H00D9F381,&H00FFFFFF,&H00000000,&H00000000,-1,0,0,0,100,100,0,0,1,0,0,7,49,20,83,1
[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
"""


def stamp(i):
    t = round(i * 100 / FPS)
    return f"0:{t//6000:02d}:{t//100%60:02d}.{t%100:02d}"


def movie(tmp):
    engine = digest(DLL)
    encoder = subprocess.Popen([
        FFMPEG, "-v", "error", "-f", "rawvideo", "-pixel_format", "rgba", "-s",
        f"{W}x{H}", "-framerate", str(FPS), "-i", "pipe:0", "-c:v", "libx264rgb",
        "-threads", "4", "-preset", "ultrafast", "-qp", "0", "capture.mkv"
    ], cwd=tmp, stdin=subprocess.PIPE)
    events, segments = [STYLES], []
    n = 0
    a = Replay(DLL)
    try:
        for k, key in enumerate(EXAMPLES):
            job = a(op="example", id=key)
            name, total = job["catalog"][key][1], job["total"]
            runs = [r for r in job["timeline"]["runs"] if r[4:6] == [3, 1]]
            assert len(runs) == 48 and job["ended"]
            win = job["flip_window"]
            i0 = n
            stages = [(0., win["start"], 6., "T1  背面轴颈", 516),
                      (win["start"], win["end"], 8., "夹持翻面  180°", 516)]
            start = win["end"]
            for step, change in enumerate(job["changes"]):
                phase = ("正面轮毂", "中心孔与沉台", "八孔与沉台")[step]
                stop = change["start"]
                stages.append((start, stop, (4., 3.5, 7.)[step], f"T{step+1}  {phase}", 516))
                start = change["end"]
                stages.append((stop, start, (start-stop)/2.5, f"自动换刀  T{step+1} → T{step+2}", 517))
            # One uninterrupted clock. Retractions and indexing movements are
            # retained between the finishing passes and all the way to M30.
            stages.append((start, runs[0][0], 1.3, "T4  摆入流道", 516))
            for j, run in enumerate(runs):
                title = ("开粗一", "开粗二", "侧铣一", "侧铣二")[j%4]
                duration = (2.6, 2.4, 2.6, 2.1)[j%4] if j//4 in (0, 11) else 1.35
                end = runs[j+1][0] if j+1 < len(runs) else run[1]
                stages.append((run[0], end, duration, f"T4  流道 {j//4+1:02}/12 · {title}", 516))
            stages.append((runs[-1][1], total, 2., "退刀回正", 516))
            stages.append((total, total, 7., "加工成品", 32))
            last = 0.
            log = []
            final_yaw, final_el, zoom = finish_camera(key)
            for start, stop, duration, label, flags in stages:
                assert start == last
                last = stop
                steps = round(duration*FPS)
                rate = (stop-start)*FPS/steps
                print(name, label, n, round(start, 2), round(stop, 2), flush=True)
                log.append(dict(phase=label, first_frame=n, frames=steps, start=start, end=stop))
                events.append(f"Dialogue: 0,{stamp(n)},{stamp(n+steps)},title,,0,0,0,,{name}   /   {label}\n")
                for i in range(steps):
                    u = i/steps
                    t = start+(stop-start)*u
                    if flags == 32:
                        # Orbit the camera without advancing the cutter or
                        # loading the design mesh. Settle on the library view.
                        f = i/(steps-1)
                        camera = (final_yaw-math.tau*(1-f*f*(3-2*f)),
                                  final_el-1.32*math.sin(math.pi*f)**2, zoom)
                    elif flags == 517:
                        camera = (0., 0., 1.)
                    elif start == win["start"]:
                        camera = (.83-.16*math.sin(u*math.pi), .4, .72)
                    elif start < job["changes"][-1]["end"]:
                        camera = (.83-.34*math.sin(u*math.pi), .43+.24*math.sin(u*math.pi), .79)
                    else:
                        phase = (t-runs[0][0])/(total-runs[0][0])
                        camera = (CAMERA[0]+.25*math.sin(phase*math.tau*2),
                                  CAMERA[1]+.13*math.sin(phase*math.tau*3),
                                  CAMERA[2]+.13*math.sin(phase*math.pi))
                    try:
                        img, s, _ = frame(a, W, H, t, flags | (1 << 26), *camera)
                    except AssertionError:
                        print(t, a(op="status"), flush=True)
                        raise
                    assert abs(t-s[10]) < .001 and not s[22]
                    encoder.stdin.write(img[:H].tobytes())
                    if flags == 32:
                        assert s[16]/s[17] > .80
                        caption = f'M30   /   {s[16]/1000:5.1f} cm³   /   {s[16]/s[17]*100:.1f}%'
                    else:
                        caption = f"A {s[3]:05.1f}°    C {s[4]:06.1f}°    {rate:.1f}×"
                    events.append(f"Dialogue: 1,{stamp(n)},{stamp(n+1)},data,,0,0,0,,{caption}\n")
                    n += 1
            assert last == total
            replay = a(op="verify")
            assert replay["alarm"] is None and abs(replay["removed"]-s[16]) < .001
            segments.append(dict(id=key, name=name, removed_mm3=s[16], first_frame=i0, frames=n-i0, operations=log))
    finally:
        a.close()
        encoder.stdin.close()
        encoder.wait()
    assert encoder.returncode == 0
    (tmp / "axis.ass").write_text("".join(events), encoding="utf-8-sig")
    out = OUT / "AXIS-526.mp4"
    subprocess.run([
        FFMPEG, "-hide_banner", "-loglevel", "error", "-y", "-i", "capture.mkv",
        "-vf", "drawbox=x=26:y=26:w=524:h=103:color=0x0a131f@0.86:t=fill,drawbox=x=26:y=26:w=4:h=103:color=0x81f3d9:t=fill,ass=axis.ass",
        "-c:v", "libx264", "-threads", "6", "-preset", "fast", "-crf", "16",
        "-pix_fmt", "yuv420p", "-movflags", "+faststart", str(out)
    ], cwd=tmp, check=True)
    json_save(OUT / "video.json", dict(engine=engine, fps=FPS, sha256=digest(out), frames=n, clips=segments))
    print(out, out.stat().st_size, n, flush=True)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(dir=OUT) as d:
        movie(Path(d))
