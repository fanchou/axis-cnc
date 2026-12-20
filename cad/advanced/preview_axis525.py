"""Render all operations of each example, with time compression and live axis telemetry."""
import FreeCAD
import shutil
import subprocess
import tempfile
import math
from pathlib import Path
from verify_axis525 import finish_camera, CAMERA, EXAMPLES, DLL, OUT, Replay, digest, frame, json_save, read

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
    checks = read(OUT / "checks.json")
    assert digest(DLL) == checks["engine"]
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
            info = checks["examples"][k]
            assert info["qualified"] and info["id"] == key
            name, total = info["name"], job["total"]
            i0 = n
            stages = []
            start = 0.
            for step, change in enumerate(job["changes"]):
                phase = ("外形与流道" if key == 24 else "外形与轴肩", "中心孔与沉台", "安装孔组")[step]
                stop = change["start"]
                stages.append((start, stop, (10., 3.5, 5.)[step], f"T{step+1}  {phase}", 516))
                start = change["end"]
                stages.append((stop, start, (start-stop)/2.5, f"自动换刀  T{step+1} → T{step+2}", 517))
            # One uninterrupted clock. Retractions and indexing movements are
            # retained between the finishing passes and all the way to M30.
            stages.append((start, total, (total-start)/2.4, "T4  五轴联动", 516))
            stages.append((total, total, 4.5, "加工成品", 32))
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
                events.append(f"Dialogue: 0,{stamp(n)},{stamp(n+steps)},title,,0,0,0,,0{k+1}  {name}   /   {label}\n")
                for i in range(steps):
                    u = i/steps
                    t = start+(stop-start)*u
                    if flags == 32:
                        # Orbit the camera without advancing the cutter or
                        # loading the design mesh. Settle on the library view.
                        f = i/(steps-1)
                        camera = (final_yaw-math.tau*(1-f*f*(3-2*f)),
                                  final_el-.26*math.sin(math.pi*f), zoom)
                    elif flags == 517:
                        camera = (0., 0., 1.)
                    elif start < job["changes"][-1]["end"]:
                        camera = (-.82+.34*math.sin(u*math.pi), .43+.24*math.sin(u*math.pi), .79)
                    else:
                        camera = CAMERA
                    img, s, _ = frame(a, W, H, t, flags | (1 << 26), *camera)
                    assert abs(t-s[10]) < .001 and not s[22]
                    encoder.stdin.write(img[:H].tobytes())
                    if flags == 32:
                        assert abs(s[16]-info["removed_mm3"]) < .001
                        caption = f'M30   /   {s[16]/1000:5.1f} cm³   /   {info["removed_pct"]:.1f}%'
                    else:
                        caption = f"A {s[3]:05.1f}°    C {s[4]:06.1f}°    {rate:.1f}×"
                    events.append(f"Dialogue: 1,{stamp(n)},{stamp(n+1)},data,,0,0,0,,{caption}\n")
                    n += 1
            assert last == total
            segments.append(dict(id=key, name=name, first_frame=i0, frames=n-i0, operations=log))
    finally:
        a.close()
        encoder.stdin.close()
        encoder.wait()
    assert encoder.returncode == 0
    (tmp / "axis.ass").write_text("".join(events), encoding="utf-8-sig")
    out = OUT / "AXIS-525.mp4"
    subprocess.run([
        FFMPEG, "-hide_banner", "-loglevel", "error", "-y", "-i", "capture.mkv",
        "-vf", "drawbox=x=26:y=26:w=462:h=103:color=0x0a131f@0.86:t=fill,drawbox=x=26:y=26:w=4:h=103:color=0x81f3d9:t=fill,ass=axis.ass",
        "-c:v", "libx264", "-threads", "6", "-preset", "fast", "-crf", "16",
        "-pix_fmt", "yuv420p", "-movflags", "+faststart", str(out)
    ], cwd=tmp, check=True)
    json_save(OUT / "video.json", dict(fps=FPS, sha256=digest(out), frames=n, clips=segments))
    print(out, out.stat().st_size, n, flush=True)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(dir=OUT) as d:
        movie(Path(d))
