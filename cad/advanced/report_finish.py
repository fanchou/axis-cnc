"""Reproduce the offline display comparison from two complete engine replays."""
import base64, json, hashlib
from pathlib import Path
from html import escape

ROOT=Path(__file__).resolve().parents[2]
OUT=ROOT/'reports/finish'
parts={'rose':'初绽 · 黄铜玫瑰','impeller':'扭叶叶轮','plate':'蛇形流道冷板',
       'gear':'渐开线齿轮','rocker':'轻量化摇臂','barrel':'圆柱凸轮','yoke':'双耳回转支座'}

def fingerprint(f):
    return hashlib.sha256(f.read_bytes()).hexdigest()

def generate():
    checks={}
    views=[]
    versions={'before':'5.5.0','after':'5.6.0'}
    engines={tag:fingerprint(ROOT/'build'/('AXIS-CNC-v'+version)/'cnc_engine.dll')
             for tag,version in versions.items()}
    for part,title in parts.items():
        old,new=[json.loads((OUT/tag/part/'metrics.json').read_bytes()) for tag in versions]
        assert old['dll']==engines['before'] and new['dll']==engines['after']
        for key in ['solid','segments','support','export_sha256']:
            assert old[key]==new[key],(part,key)
        for name in ['partial','front','back','detail','top','far','large','side','heat','restored']:
            assert old[name]['removed']==new[name]['removed'],(part,name)
        if part=='rose':
            assert new['blank_ring_amplitude']<.25
            assert new['detail']['contrast']<old['detail']['contrast']*.30
            assert new['side']['contrast']<old['side']['contrast']*.25
        if part=='plate':
            assert new['side']['contrast']<old['side']['contrast']*.75
        checks[part]=dict(name=title,segments=new['segments'],removed_mm3=new['front']['removed'],
                          export_sha256=new['export_sha256'],solid=new['solid'],support=new['support'],
                          pixel_contrast={view:[old[view]['contrast'],new[view]['contrast']]
                                          for view in ['front','detail','side','large']})
        print(part,new['segments'],new['export_sha256'][:16],flush=True)
        def pair(label,key):
            frames=[]
            for tag in versions:
                src=base64.b64encode((OUT/tag/part/(key+'.png')).read_bytes()).decode()
                frames.append('data:image/png;base64,'+src)
            views.append([label,*frames])
        if part=='rose':
            for label,key in [('花瓣细节','detail'),('整朵','front'),('背面','back'),('侧面','side'),
                              ('加工中','partial'),('黄铜圆料','blank')]:
                pair(label,key)
        else:
            pair(title,'detail' if part=='plate' else 'front')
    (OUT/'check.json').write_text(json.dumps(dict(engines=engines,checks=checks),ensure_ascii=False,indent=2),encoding='utf8')
    page="""<!doctype html><html lang="zh-CN"><meta charset="UTF-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>AXIS · 去料表面对照</title><style>
*{box-sizing:border-box}body{margin:0;font:15px/1.65 "Microsoft YaHei UI",sans-serif;background:#10161b;color:#eef1f4}
main{max-width:972px;margin:auto;padding:26px 32px 72px}header,section{display:flex;justify-content:space-between;align-items:center;gap:16px}
header{letter-spacing:.06em;color:#d9b479;border-bottom:1px solid #354047;padding-bottom:14px}
h1{font-size:32px;margin:18px 0 2px}aside{display:flex;margin:16px 0 12px;flex-wrap:wrap;gap:5px}p{color:#b6c3cd;margin:6px 0}
button{font:inherit;font-size:14px;padding:5px 12px;color:inherit;border:1px solid #3c4a54;background:#172027;border-radius:5px;cursor:pointer}
button[aria-pressed=true]{background:#f3c786;color:#15171a;border-color:#f3c786}button:hover{border-color:#f3c786}
figure{width:100%;max-width:896px;margin:0 auto;aspect-ratio:896/638;position:relative;overflow:hidden;--split:42%}
img{display:block;width:100%;height:100%;position:absolute;inset:0;user-select:none}
#old{clip-path:inset(0 calc(100% - var(--split)) 0 0)}
#divider{position:absolute;left:var(--split);height:100%;width:2px;background:#ffdda2;pointer-events:none}
input{accent-color:#f3c786;width:100%;height:24px}strong{font-weight:500;background:#12181ec9;position:absolute;padding:4px 9px;border-radius:3px;top:10px;left:10px}
strong+strong{left:auto;right:10px;color:#f3c786}figure #grip{position:absolute;left:var(--split);top:50%;transform:translate(-50%,-50%);border-radius:100%;background:#ffdda2;color:#141c21;width:34px;text-align:center;line-height:34px}
figure{touch-action:pan-y;cursor:ew-resize}h2{font-size:20px;margin:30px 0 6px}
table{border-collapse:collapse;width:100%;white-space:nowrap}td,th{border-bottom:1px solid #334149;padding:10px 7px;text-align:right;font-variant-numeric:tabular-nums}
td:first-child,th:first-child{text-align:left}td:last-child{font:13px Consolas,monospace;color:#91cfbe}
@media(max-width:600px){main{padding:15px}h1{font-size:24px}body{font-size:13px}button{padding:4px 9px;font-size:13px}strong{font-size:12px}}
</style><main>
<header><span>AXIS　/　5.6</span><span>同一刀路　·　同一视角　·　实际余料</span></header>
<h1>去料表面对照</h1><p>拖动金色分界线，比较两版模拟器的原始渲染帧。选择下方的零件和视角可切换画面。</p>
<aside id="tabs"></aside><figure id="frame"><img id="new" alt="新版"><img id="old" alt="旧版">
<strong>5.5</strong><strong>5.6</strong><div id="divider"></div><div id="grip">↔</div></figure>
<section><span>新版</span><input id="slider" aria-label="左右对照位置" type="range" min="0" max="100" value="42"><span>旧版</span></section>
<h2>七件余料的核对结果</h2>
<p>每件都从原毛坯重放至结束。新旧版本的去料量、三维偏差、支撑检查和余料 STL 文件哈希分别一致。部分案例保留了待加工区域，下表只核对版本间的一致性。</p>
<div style="overflow:auto"><table><tr><th>零件</th><th>运动段</th><th>去料量 cm³</th><th>两版余料的 SHA-256 前 16 位</th></tr>"""
    for q in checks.values():
        page+=f"""<tr><td>{escape(q['name'])}</td><td>{q['segments']:,}</td><td>{q['removed_mm3']/1000:.3f}</td><td>{q['export_sha256'][:16]}</td></tr>"""
    page+="""</table></div><h2>查看原始数据</h2><p>在 5.6 的工位工具栏点「原始网格」，即可查看逐列去料的结果。测量和顶面差视图直接使用采样网格。曲面显示不改变刀路、几何验收或 STL 导出。实物表面粗糙度仍需实测。</p></main>
<script>const views="""+json.dumps(views,ensure_ascii=False)+""";
const select=id=>document.getElementById(id),frame=select('frame'),slider=select('slider');
function split(v){slider.value=v;frame.style.setProperty('--split',slider.value+'%')}
function choose(i){select('old').src=views[i][1];select('new').src=views[i][2];
   document.querySelectorAll('button').forEach((b,j)=>b.setAttribute('aria-pressed',j===i))}
for (const [i,v] of views.entries()) {const b=document.createElement('button');b.textContent=v[0];b.onclick=()=>choose(i);select('tabs').appendChild(b)}
slider.oninput=()=>split(slider.value);frame.ondragstart=e=>e.preventDefault();
function drag(e){const r=frame.getBoundingClientRect();split(Math.round(100*(e.clientX-r.left)/r.width))}
frame.onpointerdown=e=>{frame.setPointerCapture(e.pointerId);drag(e)};
frame.onpointermove=e=>{if(frame.hasPointerCapture(e.pointerId))drag(e)};
choose(0)</script></html>"""
    (OUT/'index.html').write_text(page,encoding='utf8')

if __name__=='__main__':generate()
