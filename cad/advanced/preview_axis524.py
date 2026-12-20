"""Render 30 fps extracts at native program speed, with measured A/C telemetry."""
import FreeCAD
import shutil
import subprocess
import tempfile
from pathlib import Path
from verify_axis524 import CAMERA, EXAMPLES, DLL, OUT, Replay, digest, frame, json_save, read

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
    return f"0:00:{t//100:02d}.{t%100:02d}"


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
            runs = info["joint_runs"]
            start = runs[0 if k == 0 else -1 if k == 1 else -2][0]
            stop = runs[-1][1]
            i0 = n
            print(info["name"], round(start, 3), round(stop, 3), flush=True)
            for i in range(round((stop - start) * FPS)):
                t = start + i / FPS
                img, s, _ = frame(a, W, H, t, 516 | (1 << 26), *CAMERA)
                assert abs(t - s[10]) < .001
                encoder.stdin.write(img[:H].tobytes())
                events.append(f"Dialogue: 1,{stamp(n)},{stamp(n+1)},data,,0,0,0,,A {s[3]:05.1f}°   C {s[4]:05.1f}°\n")
                n += 1
            events.append(f"Dialogue: 0,{stamp(i0)},{stamp(n)},title,,0,0,0,,0{k+1}  /  {info['name']}\n")
            segments.append(dict(id=key, name=info["name"], program_start=start, program_end=stop, first_frame=i0, frames=n-i0))
    finally:
        a.close()
        encoder.stdin.close()
        encoder.wait()
    assert encoder.returncode == 0
    (tmp / "axis.ass").write_text("".join(events), encoding="utf-8-sig")
    out = OUT / "AXIS-five-axis.mp4"
    subprocess.run([
        FFMPEG, "-hide_banner", "-loglevel", "error", "-y", "-i", "capture.mkv",
        "-vf", "drawbox=x=26:y=26:w=296:h=103:color=0x0a131f@0.86:t=fill,drawbox=x=26:y=26:w=4:h=103:color=0x81f3d9:t=fill,ass=axis.ass",
        "-c:v", "libx264", "-threads", "6", "-preset", "fast", "-crf", "16",
        "-pix_fmt", "yuv420p", "-movflags", "+faststart", str(out)
    ], cwd=tmp, check=True)
    json_save(OUT / "video.json", dict(fps=FPS, sha256=digest(out), frames=n, clips=segments))
    print(out, out.stat().st_size, n, flush=True)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(dir=OUT) as d:
        movie(Path(d))
