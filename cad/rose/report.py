"""Build the offline Chinese inspection record from the verified run."""
from design import *
import zipfile,base64
from html import escape

def read(name):
    return json.loads((REPORT/name).read_bytes())

def build():
    run=read('verification.json')
    step=read('step-check.json')
    nest=read('nest-check.json')
    regular,fine=run['regular'],run['fine']
    assert run['step_sha256']==step['step_sha256']==sha(OUT/'rose.step')
    assert run['stock_sha256']==step['stock_sha256']==nest['stock_sha256']
    assert sha(REPORT/'rose.axis')==run['project_sha256']
    assert run['stl_sha256']==sha(OUT/'rose.stl') and sha(OUT/'nest.step')==nest['nest_sha256']
    assert regular['solid']['passed'] and fine['solid']['passed'] and run['project_replay_equal']
    assert not (step['unmatched'] or step['removed_inside_step'] or step['over']['above_limit'] or step['left']['above_limit'])
    panels=[
        ('rose','花型','设计渲染 · 六片外瓣向外展开，内圈花瓣向中心收紧。'),
        ('profile','侧面','设计渲染 · 下部收拢成花托，中心留有定位平面。'),
        ('blank','圆料','AXIS · Ø66 × 31 mm 黄铜圆料，先从花托侧加工。'),
        ('rear','花托','AXIS · 背面精铣完成，六处瓣缝已经铣通。'),
        ('flip','翻面','AXIS · 保留背面去料结果，绕 X 轴翻转，准备铣出花心。'),
        ('rough','开粗','AXIS · 从正面分层开粗。'),
        ('machining','精铣','AXIS · 球头刀沿花瓣包络去料。'),
        ('result','仿真正面','AXIS · 最终实际余料，保留了离散网格的表面纹理。'),
        ('underside','仿真背面','AXIS · 从底面检查收腰花托和瓣缝。'),
        ('side','仿真侧面','AXIS · 从侧面检查成品的轴向厚度。'),
        ('nest','仿形托座','独立 CAD 方案 · 中央定位，肩部为粘接层预留间隙。'),
        ('seated','试装','独立 CAD 配合示意 · AXIS 全程校验采用理想粘接底板，未装入此托座。')]
    gallery=[]
    for i,(key,title,caption) in enumerate(panels):
        data=base64.b64encode((REPORT/(key+'.png')).read_bytes()).decode('ascii')
        gallery.append(f'<figure {"hidden" if i else ""}><img alt="{title}" src="data:image/png;base64,{data}"><figcaption>{caption}</figcaption></figure>')
    tabs=''.join(f'<button aria-pressed="{str(not i).lower()}">{p[1]}</button>' for i,p in enumerate(panels))
    rows=''
    for name,s in [('标准网格',regular['solid']),('加密网格',fine['solid'])]:
        rows+=f"""<tr><td>{name}</td><td>{s['step'][0]:g}</td><td>{s['columns']:,}</td><td>{s['max_over']:.5f}</td><td>{s['max_left']:.5f}</td><td>{s['deep']+s['high']}</td></tr>"""
    rows+=f"""<tr><td>直接对照 STEP</td><td>{step['step_mm']}</td><td>{step['total_columns']:,}</td><td>{step['over']['max_mm']:.5f}</td><td>{step['left']['max_mm']:.5f}</td><td>0</td></tr>"""
    tools=''
    for t,k in zip(regular['process']['tools'],run['setup']['tools']):
        tools+=f"""<li><strong>T{t['id']}　Ø{k['diameter']:g} {'球头刀' if k['ball'] else '平底刀'}</strong><span>{t['volume']/1000:.3f} cm³</span></li>"""
    page="""<!doctype html><html lang="zh-CN"><meta charset="UTF-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>初绽 · 整料黄铜玫瑰 | AXIS 5.5</title><style>
*{box-sizing:border-box}body{margin:0;background:#0f1518;color:#eeeae2;font:15px/1.7 'Microsoft YaHei UI',sans-serif}
main{max-width:1216px;margin:auto;padding:32px 4vw 65px}ul{list-style:none;padding:0;margin:0}header,li{display:flex;justify-content:space-between;align-items:center;border-bottom:1px solid #435057;padding:12px 0}
header{font:13px Consolas,sans-serif;letter-spacing:.09em;color:#dfb77c}h1{font-size:clamp(30px,4vw,48px);line-height:1.3;margin:32px 0 6px}h2{font-size:21px;margin:28px 0 14px}
p,figcaption{color:#bbc7ca;margin:6px 0 15px}nav{display:flex;gap:6px;flex-wrap:wrap;margin:24px 0 12px}
button{cursor:pointer;border:1px solid #465257;background:transparent;color:#ccd7d8;padding:6px 11px;border-radius:4px;font:inherit}
button[aria-pressed=true]{background:#ebc48a;color:#141b1f;border-color:#ebc48a}button:hover{border-color:#e8c57d}
figure{margin:0}img{width:100%;height:clamp(230px,56vh,630px);object-fit:contain;background:#0a0e11;display:block}
figcaption{padding:9px 0;font-size:14px}section,.metrics{display:grid;grid-template-columns:1fr 1fr;gap:38px}
.metrics{grid-template-columns:repeat(4,1fr);border-block:1px solid #435057;padding:18px 0;gap:16px;color:#adc0c6}
b{display:block;color:#f3ce94;font:26px/1.5 Consolas,monospace}strong{font-weight:500}table{border-collapse:collapse;width:100%;font-variant-numeric:tabular-nums;white-space:nowrap}
th,td{text-align:right;padding:11px;border-bottom:1px solid #35444d}th{font-size:14px;color:#acbec3}th:first-child,td:first-child{text-align:left}
aside{margin-top:26px;background:#20282a;border-left:3px solid #d8ac6a;padding:15px 20px}footer{color:#819596;font:12px/1.8 Consolas,monospace;overflow-wrap:anywhere;margin-top:25px}
@media(max-width:740px){main{padding:18px}section{display:block}.metrics{grid-template-columns:1fr 1fr}b{font-size:22px}button{font-size:13px;padding:5px 8px}}
</style><main><header><span>AXIS　/　CNC　5.5</span><span>离线仿真验收　/　mm</span></header>"""
    page+=f"""<h1>初绽 · 黄铜玫瑰</h1><p>整料双面铣削　 /　 64 × 58.03 × 31 mm　 /　 一次翻面　 /　 单一封闭实体</p>
<nav aria-label="切换视图">{tabs}</nav>{''.join(gallery)}
<div class="metrics"><div>运动段<b>{run['segments']:,}</b></div><div>模拟去料<b>{regular['removed']/1000:.3f} cm³</b></div>
<div>估算成品质量<b>{regular['material']['remaining_g']:.2f} g</b></div><div>加密网格超差列<b>0</b></div></div>
<h2>三维几何验收</h2><p>每列分别计算多留和误切的材料厚度。过切限值 0.020 mm，残料限值 0.050 mm。两档网格均从毛坯重放全部刀路，最后保留一个连通实体，未出现仿真报警。</p>
<div style="overflow:auto"><table><thead><tr><th>核对方式</th><th>间距</th><th>网格列</th><th>最大过切</th><th>最大残料</th><th>超差列</th></tr></thead><tbody>{rows}</tbody></table></div>
<p>前两项使用封闭 STL 目标。第三项直接将导出的余料与 STEP 曲面求交，{step['matched']:,} 个有料位置全部匹配，未发现应保留实体的空列。成品采样最小轴向厚度 {step['min_cut_vertical_web_mm']:.3f} mm。重新打开独立工程后的去料量和几何验收结果一致。</p>
<section><div><h2>四把刀的模拟去料量</h2><ul>{tools}</ul></div><div><h2>两次装夹</h2>
<p>先加工花托、背面的起伏和外轮廓。绕 X 轴翻转后保留已切形状，从正面开粗、半精铣，再用小球刀交叉精铣陡壁。两次装夹均采用固定刀轴。</p>
<p>仿真采用理想粘接底板，翻面后名义接触面积约 {regular['support']['seated_mm2']:.2f} mm²。附带的仿形托座另做了静态配合检查，肩部间隙约 {nest['gap_min_shoulder_mm']:.3f} 至 {nest['gap_max_shoulder_mm']:.3f} mm，未纳入机床仿真。</p></div></section>
<aside>本记录仅反映离线采样结果，未检验实际装夹强度、刀具挠曲、机床误差或成品表面粗糙度。工程包含专用的 AXIS_FLIP_X 换装指令，不能直接下发机床。</aside>
<footer>STEP SHA-256　{run['step_sha256']}<br>AXIS SHA-256　{run['project_sha256']}</footer></main>"""
    page+="""<script>const tabs=[...document.querySelectorAll('button')],views=[...document.querySelectorAll('figure')];
tabs.forEach((b,i)=>b.addEventListener('click',()=>{tabs.forEach((t,j)=>t.setAttribute('aria-pressed',j===i));views.forEach((v,j)=>v.hidden=j!==i)}))</script></html>"""
    (REPORT/'index.html').write_text(page,encoding='utf8')
    package=REPORT/'黄铜玫瑰-加工资料.zip'
    with zipfile.ZipFile(package,'w',zipfile.ZIP_DEFLATED,compresslevel=5) as z:
        for name in ['rose.step','rose.FCStd','rose.stl','nest.step','brep.json','check.json','step-fit.json']:
            z.write(OUT/name,name)
        for name in ['rose.axis','verification.json','step-check.json','nest-check.json','index.html','cut-stl.zip','rose.png','profile.png']:
            z.write(REPORT/name,name)
        z.write(HERE/'README.md','加工与验收说明.txt')
    with zipfile.ZipFile(package) as z:assert not z.testzip()
    print(package,package.stat().st_size)
if __name__=='__main__':build()
