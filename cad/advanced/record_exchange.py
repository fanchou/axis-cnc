"""Render frames from the release DLL at physical timing, then replay the handoff at half speed."""
from pathlib import Path
import ctypes as ct
import subprocess
from tempfile import TemporaryDirectory
from verify_axis59 import DLL, OUT, Replay, digest, json_save
from verify_workpieces import png

W,H,FPS=1280,720,30
HEADERS="""[Script Info]
ScriptType: v4.00+
PlayResX: 1280
PlayResY: 720
ScaledBorderAndShadow: yes
[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
Style: Title,Microsoft YaHei UI,28,&H00FFFFFF,&H00FFFFFF,&H00151D23,&H00151D23,-1,0,0,0,100,100,0,0,1,0,0,7,0,0,0,1
Style: Small,Microsoft YaHei UI,21,&H00DBE4EF,&H00FFFFFF,&H00151D23,&H00151D23,0,0,0,0,100,100,0,0,1,0,0,7,0,0,0,1
Style: Stage,Microsoft YaHei UI,29,&H00C2EA76,&H00FFFFFF,&H00151D23,&H00151D23,-1,0,0,0,100,100,0,0,1,0,0,7,0,0,0,1
[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
"""
PHASES=['退刀至换刀位','主轴定向','刀库进给','承接旧刀 · 松刀','主轴抬升','刀盘转位','主轴落座','拉紧新刀','刀库退回','返回加工位']

def stamp(t):
    return f'0:00:{max(t,0):05.2f}'

def title(a,b,x,y,style,text):
    return f'Dialogue: 1,{stamp(a)},{stamp(b)},{style},,0,0,0,,{{\\pos({x},{y})}}{text}\n'

def render():
    a=Replay(DLL)
    try:
        job=a(op='workpiece',key='yoke')
        c=job['changes'][0]
        assert [job['setup']['tools'][c[k]]['id'] for k in ('old','new')]==[1,2]
        e=c['edges']
        timeline=[c['start'],*e,c['end']]
        ass=HEADERS
        frames=[]
        for shot,(begin,end,speed) in enumerate([(c['start'],c['end'],1.),(e[0],e[-1],.5)]):
            first=len(frames)/FPS
            count=round(FPS*(end-begin)/speed)
            for i in range(count):
                t=begin+(i+.5)/count*(end-begin)
                camera=(0.,.4,1.,261) if not shot else (.68+.16*i/count,.135,1.40,260)
                frames.append((t,camera))
            last=len(frames)/FPS
            ass+=title(first,last,32,17,'Title','AXIS   5.9    /    自动换刀')
            ass+=title(first,last,419,21,'Small','双耳回转支座      T1   Ø6     →     T2   Ø12')
            ass+=title(first,last,1022,21,'Small','完整周期    1.0×' if not shot else '刀柄交接    0.5×')
            for i,(lo,hi) in enumerate(zip(timeline,timeline[1:])):
                lo=max(begin,lo)
                hi=min(end,hi)
                if hi<=lo:continue
                start=first+(lo-begin)/speed
                stop=min(last,first+(hi-begin)/speed)
                ass+=title(start,stop,32,662,'Stage',f'{i+1:02d}    {PHASES[i]}')
                holder=['T1 已夹持','T1 已夹持','T1 已夹持','刀叉承接','空主轴','空主轴','空主轴','装入 T2','T2 已夹持','T2 已夹持'][i]
                ass+=title(start,stop,544,668,'Small',holder)
                ass+=title(start,stop,1022,668,'Small','刀位  01   →   02')
        dest=OUT/'ATC.mp4'
        with TemporaryDirectory() as tmp:
            Path(tmp,'timeline.ass').write_text(ass,encoding='utf-8-sig')
            filters='drawbox=x=0:y=0:w=iw:h=63:color=0x0a121b@0.88:t=fill,drawbox=x=0:y=648:w=iw:h=72:color=0x0a121b@0.9:t=fill,ass=timeline.ass'
            cmd=['ffmpeg','-loglevel','error','-y','-f','rawvideo','-pixel_format','rgba','-video_size',f'{W}x{H}','-r',str(FPS),'-i','-','-vf',filters,'-c:v','libx264','-preset','fast','-threads','4','-crf','16','-pix_fmt','yuv420p','-movflags','+faststart',str(dest)]
            with subprocess.Popen(cmd,cwd=tmp,stdin=subprocess.PIPE,creationflags=getattr(subprocess,'CREATE_NO_WINDOW',0)) as proc:
                for i,(t,camera) in enumerate(frames):
                    p=a.render(a.ptr,W,H,t,*camera)
                    d=a.dll.cnc_data(a.ptr)
                    assert p and not d[22] and d[18]==0. and abs(d[10]-t)<1e-7
                    proc.stdin.write(ct.string_at(p,W*H*4))
                proc.stdin.close()
                assert proc.wait()==0
        for name,t in [('docked',e[2]),('unloaded',e[4]),('pickup',e[6]),('loaded',e[8]-.001)]:
            p=a.render(a.ptr,W,H,t,0,.4,1,261)
            png(OUT/(name+'.png'),W,H,ct.string_at(p,W*H*4))
        json_save(OUT/'movie.json',dict(engine=digest(DLL),sha=digest(dest),frames=len(frames),fps=FPS,change=c))
        print(dest,len(frames),digest(dest))
    finally:
        a.close()


if __name__=='__main__':
    render()
