"""Inspect original 5.13 rocker, using independent STEP faces and two sweep directions."""
import FreeCAD as App
import Part
import numpy as np
from verify_axis513 import (DLL, Replay, OUT, read, json_save, digest, program_hash)
from verify_axis512 import MODELS, mesh

DEST = OUT / 'boss'
CAD = MODELS / 'rocker'
# STEP face ids in this revision. Indices are 1 based.
BOSSES = [('主轴座', 16, 56, -57., -28., 22.), ('短臂衬套座', 30, 59, 61., -28., 15.),
          ('长臂衬套座', 6, 4, -21., 37., 17.)]


def stats(a, points):
    data=[]
    for start in range(0, len(points), 4096):
        data.extend(a(op='normal_probes', points=points[start:start+4096]))
    e=np.array(data, dtype=float)
    assert len(e)==len(points) and np.isfinite(e).all()
    return dict(n=len(data), low=float(e.min()), high=float(e.max()), mean=float(e.mean()),
                high_at=points[int(e.argmax())], left=int((e>.05).sum()), gouge=int((e<-.02).sum()))


def measure(a, faces, shift, boss):
    name, cone, wall, cx, cy, r = boss
    slope, cylinder, top = [faces[k-1] for k in (cone,wall,8)]
    assert isinstance(slope.Surface,Part.Cone) and isinstance(cylinder.Surface,Part.Cylinder)
    assert isinstance(top.Surface,Part.Plane)
    assert abs(top.BoundBox.ZMin-16)<1e-5 and abs(top.BoundBox.ZMax-16)<1e-5
    u0,u1,v0,v1=slope.ParameterRange
    assert abs((u1-u0)-2*np.pi)<1e-7
    assert abs(cylinder.BoundBox.ZMin-17.1)<1e-5
    assert abs(cylinder.Surface.Radius-r)<1e-6
    bevel, side, deck=[],[],[]
    for u in np.linspace(u0,u1,120,endpoint=False):
        p0,p1=slope.valueAt(u,v0),slope.valueAt(u,v1)
        dx,dy=(p0.x-cx)/r,(p0.y-cy)/r
        assert abs(np.hypot(dx,dy)-1)<1e-7
        assert abs(np.hypot(p1.x-cx,p1.y-cy)-r-1.1)<1e-7
        assert abs(p0.z-17.1)<1e-7 and abs(p1.z-16.)<1e-7
        for j in range(220):
            v=v0+(v1-v0)*(j+.5)/220
            p,n=slope.valueAt(u,v),slope.normalAt(u,v)
            assert abs(n.z-2**-.5)<1e-7
            bevel.append([*(np.array(list(p))-shift),*n])
        for z in np.arange(17.15,19.,.1):
            p=App.Vector(cx+r*dx,cy+r*dy,z)
            assert cylinder.isInside(p,1e-6,True)
            side.append([*(np.array(list(p))-shift),dx,dy,0.])
        for dr in np.arange(.025,.9,.05):
            p=App.Vector(cx+(r+1.1+dr)*dx,cy+(r+1.1+dr)*dy,16.)
            assert top.isInside(p,1e-6,True)
            deck.append([*(np.array(list(p))-shift),0.,0.,1.])
    result=dict(name=name,r=r,center=[cx-shift[0],cy-shift[1]],faces=[cone,wall,8],
                bevel=stats(a,bevel),wall=stats(a,side),flat=stats(a,deck))
    print(name,[(k,round(result[k]['low'],5),round(result[k]['high'],5),
                 result[k]['left'],result[k]['n']) for k in ('bevel','wall','flat')],flush=True)
    return result


def profile(a,j,row):
    """Use vertical cutter sweeps to locate each transition along the +X ray."""
    cx,cy=row['center']
    r=row['r']
    nc=j['code'].splitlines()
    def probe(x):
        p=a(op='probe',x=cx+r+x,y=cy,time=j['total'])
        return p['z'],p['line']
    spans=[]
    for x in np.arange(-.05,1.961,.01):
        z,line=probe(x)
        if not spans or abs(spans[-1]['z']-z)>.001:
            lo,hi=x-.01,x
            if spans:
                prev=spans[-1]['z']
                assert z<prev
                for _ in range(9):
                    mid=(lo+hi)/2
                    if abs(probe(mid)[0]-prev)<.001:
                        lo=mid
                    else:
                        hi=mid
            spans.append(dict(x=round(float(hi),5),z=round(z,5),line=line,
                              command=nc[line-1] if line else None))
    print(row['name'],[(q['x'],q['z']) for q in spans],flush=True)
    assert [p['z'] for p in spans[-7:]]==[-9.,-11.,-11.2,-11.4,-11.6,-11.8,-12.]
    assert abs(spans[-6]['x']-.1)<.01
    assert abs(spans[-6]['x']-row['wall']['high'])<.001
    assert all(abs(s['x']-.1-i*.2)<.01 for i,s in enumerate(spans[-6:]))
    return spans


def chart(row):
    # Plot at equal radial/axial scale. The right panel magnifies the shoulder.
    s=['<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1080 595" role="img" '
       'aria-label="凸台和台基沿正 X 方向的刀路截面与 STEP 截面对比">',
       '<rect width="1080" height="595" fill="#101821" rx="10"/>',
       '<g font-family="Microsoft YaHei, sans-serif" font-size="16" fill="#d7e2eb">']
    def text(x,y,t,col='#d7e2eb',size=16,anchor='start'):
        s.append(f'<text x="{x}" y="{y}" font-size="{size}" fill="{col}" text-anchor="{anchor}">{t}</text>')
    def line(x1,y1,x2,y2,col='#30404f'):
        s.append(f'<path d="M{x1} {y1}L{x2} {y2}" stroke="{col}" fill="none"/>')
    teal='#66e7ce'
    gold='#ffad57'
    text(28,34,row['name']+'　R'+str(int(row['r']))+'　·　沿 +X 的径向截面',size=18)
    text(510,34,'━  STEP 设计轮廓',teal)
    text(710,34,'━  仿真去料后轮廓',gold)
    text(1048,34,'单位　mm',anchor='end')
    line(25,53,1055,53)
    line(407,77,407,566)
    for full,x0,z0,k in [(True,127,-8.8,132),(False,535,-10.72,260)]:
        y0=91 if full else 132
        X=lambda dx: round(x0+dx*k,3)
        Y=lambda z: round(y0+(z0-z)*k,3)
        text(28 if full else 434,83, '圆柱壁下段' if full else '45° 斜面与相邻平面',size=17)
        end=1.91
        bottom=Y(-12.16)
        for z in ([-9.,-10.,-10.9,-12.] if full else [-10.9,-11.2,-11.4,-11.6,-11.8,-12.]):
            line(x0-35,Y(z),X(end),Y(z))
            text(x0-42,Y(z)+5,'Z '+format(z,'.1f'),'#a3b7c7',14,'end')
        def path(seq):
            return ' '.join(f'{X(x)},{Y(z)}' for x,z in seq)
        ref=[(0,z0),(0,-10.9),(1.1,-12),(end,-12)]
        actual=[]
        for pt in row['profile'][1:]:
            if pt['z']<z0:
                actual.extend([(pt['x'],actual[-1][1] if actual else z0),(pt['x'],pt['z'])])
        actual.append((end,-12))
        s.append(f'<polygon points="{path(ref)} {X(end)},{bottom} {x0-14},{bottom} {x0-14},{y0}" fill="#203844"/>')
        s.append(f'<polygon points="{path(actual+ref[::-1])}" fill="#ff9f444c"/>')
        for seq,col in ((actual,gold),(ref,teal)):
            s.append(f'<polyline points="{path(seq)}" stroke="{col}" fill="none" stroke-width="2.6"/>')
        if full:
            line(X(.1),Y(-9.68),X(.37),Y(-9.45),gold)
            text(X(.42),Y(-9.45),'壁面多留约 0.10',gold)
            text(X(.42),Y(-9.45)+25,'Z −9 到 −10.9','#a3b7c7',15)
            line(X(0),Y(-10.9),X(.75),Y(-10.6),teal)
            text(X(.79),Y(-10.6)+4,'斜面起点',teal)
        else:
            line(X(.5),Y(-11.28),X(.82),Y(-10.98),gold)
            text(X(.86),Y(-10.98)+4,'每层下降 0.20',gold)
            line(X(1.57),Y(-12),X(1.57),Y(-11.76),teal)
            text(X(1.57),Y(-11.76)-10,'平面重合',teal,16,'middle')
            for dx in [0,.5,1.1,1.9]:
                text(X(dx),bottom+22,f'{dx:g}','#a3b7c7',14,'middle')
    text(28,570,'橙色填充表示未切到的材料。','#a3b7c7',15)
    text(780,570,'距圆柱设计外壁的径向距离　→','#a3b7c7',15,'middle')
    return ''.join(s)+'</g></svg>'


def render(report):
    html=['''<!doctype html><html lang="zh-CN"><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>摇臂 · 凸台根部截面检查</title>
<style>
body{background:#0c1117;color:#ebf2fa;max-width:1060px;margin:auto;padding:24px 4%;font:15px/1.7 "Microsoft YaHei",sans-serif;font-variant-numeric:tabular-nums}
h1{font-size:26px;margin:4px 0}p{color:#b3c4d6;margin:6px 0 18px}h2{font-size:18px}
section{display:none}label{display:inline-block;cursor:pointer;padding:6px 12px;border:1px solid #3c4d61;border-radius:5px;margin:3px 5px 14px 0}
input{position:absolute;opacity:0}input:checked+label{color:#66e7ce;background:#193a35;border-color:#47a191}
input:focus-visible+label{outline:2px solid white}
#p0:checked~.q0,#p1:checked~.q1,#p2:checked~.q2{display:block}
table{border-collapse:collapse;width:100%;white-space:nowrap}td,th{border-bottom:1px solid #354253;text-align:right;padding:7px 10px}
td:first-child,th:first-child{text-align:left}th{font-weight:normal;color:#9fb6ca}
svg{width:100%;display:block;min-width:760px}div{overflow:auto}b{color:#ffba78}
</style>
<main><h1>三支点轻量化摇臂 · 凸台根部截面</h1>
<p>AXIS 5.13　/　零件库内置程序　/　391 分 53.01 秒　/　第 61,672 行</p>
<p>平底刀的等高轮廓从 Z −9 直接下到 −11，跨过了 Z −10.9 的斜面起点。下方各层间隔 0.20 mm，留下环形台阶。水平环面已切到 Z −12。</p>''']
    for i,r in enumerate(report['results']):
        selected=' checked' if i==0 else ''
        html.append(f'<input type="radio" name="pick" id="p{i}"{selected}><label for="p{i}">{r["name"]}</label>')
    for i,r in enumerate(report['results']):
        plot=chart(r)
        (DEST/f'profile-{i}.svg').write_text(plot,encoding='utf8')
        lines='　·　'.join(f'Z {p["z"]:g} / L{p["line"]}' for p in r['profile'][-7:])
        html.append(f'<section class="q{i}"><div>{plot}</div><p>沿 +X 方向各层起点附近，最后一次去料对应的程序行<br>{lines}</p></section>')
    html.append('''<h2>沿 STEP 曲面法向复算的余料</h2>
<div><table><thead><tr><th>测量区域</th><th>测点数</th><th>最小 / mm</th><th>最大 / mm</th><th>余料超限点</th><th>过切超限点</th></tr></thead><tbody>''')
    for r in report['results']:
        for key,title in [('wall','圆柱壁下段'),('bevel','根部斜面'),('flat','水平环面')]:
            q=r[key]
            html.append(f'<tr><td>{r["name"]} · {title}</td><td>{q["n"]:,}</td><td>{q["low"]:.4f}</td>'
                        f'<td>{q["high"]:.4f}</td><td>{q["left"]:,}</td><td>{q["gouge"]:,}</td></tr>')
    html.append('''</tbody></table></div><p>正值表示留料，负值表示多切。按工程设置，余料超过 0.05 mm 或过切超过 0.02 mm 的测点计入超限。只统计列出的区域。</p>
<h2>如何复核</h2>
<p>三个凸台各取 120 个方位。每个方位取 220 个斜面点、19 个圆柱壁点和 18 个平面点。FreeCAD 从原始 STEP 读取设计位置和法向，Rust 按程序中的刀具扫掠体计算偏差。上图用另一组垂直探针沿 +X 每 0.01 mm 取样，并在台阶交界二分定位。图中水平距离沿半径测量，表格偏差沿各曲面法向测量。</p>
<p>结果来自离线仿真，未包含刀具挠曲、跳动、磨损或实物检测。此次检查没有修改原工程、刀路或显示网格。</p></main></html>''')
    (DEST/'index.html').write_text(''.join(html),encoding='utf8')


def inspect():
    DEST.mkdir(exist_ok=True,parents=True)
    geom=Part.read(str(CAD/'rocker.step'))
    assert geom.isValid() and len(geom.Solids)==1
    stl=mesh(CAD/'rocker.stl')
    shift=(stl.min((0,1)).astype(float)+stl.max((0,1)))/2
    shift[2]=stl[:,:,2].max()
    a=Replay(DLL)
    try:
        j=a(op='workpiece',key='rocker')
        ref=read(OUT/'edges.json')
        assert program_hash(j)==ref['code'] and digest(DLL)==ref['engine']
        assert digest(CAD/'rocker.stl') in j['code'].splitlines()[1]
        ver=a(op='verify')
        assert not ver['alarm'] and ver['removed']==ref['removed']
        assert abs(j['setup']['tolerance']['left_mm']-.05)<1e-7
        assert abs(j['setup']['tolerance']['over_mm']-.02)<1e-7
        lines=j['code'].splitlines()
        tool=lines.index('T4 M6')
        assert j['setup']['tools'][3]['diameter']==4
        levels=sorted(set(-float(s.split()[1][1:]) for s in lines[tool:] if s.startswith('G1 Z-')))
        root_levels=[-q for q in levels if 9<=q<=12]
        assert root_levels==[-9.,-11.,-11.2,-11.4,-11.6,-11.8,-12.]
        rows=[measure(a,geom.Faces,shift,b) for b in BOSSES]
        for row in rows:
            row['profile']=profile(a,j,row)
        report=dict(levels=root_levels,pitch=j['setup']['pitch'],tolerance=j['setup']['tolerance'],
                    dll=digest(DLL),program=program_hash(j),step=digest(CAD/'rocker.step'),
                    time=j['total'],removed=ver['removed'],offset=shift.tolist(),results=rows)
        json_save(DEST/'measurements.json',report)
        render(report)
    finally:
        a.close()


if __name__=='__main__':
    inspect()
