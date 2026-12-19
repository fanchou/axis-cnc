"""Assemble only validated results. The old report and binary stay intact."""
import base64
import hashlib
import json
from pathlib import Path
import shutil
import zipfile

from check_axis58_package import check_package
from report_precision import PARTS
from verify_axis510 import APP, DLL, BASE, OUT, ROOT, REVISED, read, digest, json_save

HERE=Path(__file__).resolve().parent
ORDER=['impeller','barrel','gear','plate','yoke','rocker','rose']


def stock_archive(output=OUT, source='after'):
    archive=output/'stock-stl.zip'
    with zipfile.ZipFile(archive,'w',zipfile.ZIP_DEFLATED,compresslevel=5) as z:
        for k in ORDER:
            z.write(output/source/(k+'.stl'),k+'.stl')
    with zipfile.ZipFile(archive) as z:
        for k in ORDER:
            sha=hashlib.sha256()
            with z.open(k+'.stl') as stl:
                for block in iter(lambda: stl.read(1024*1024),b''):
                    sha.update(block)
            assert sha.hexdigest()==read(output/source/(k+'.json'))['export']['sha256']
    print(archive,archive.stat().st_size,digest(archive),flush=True)


def pack():
    engine=digest(DLL)
    assert engine==digest(ROOT/'native/target/release/cnc_engine.dll')
    assert digest(APP/'data/flutter_assets/cad/advanced/solid_cam.py')==digest(HERE/'solid_cam.py')
    summary=dict(engine=engine,cases={},events=0,samples=0)
    media={}
    for k in ORDER:
        now=read(OUT/'after'/(k+'.json'))
        old=read(BASE/(k+'.json'))
        assert now['sha']==engine and now['export']['sha256']==digest(OUT/'after'/(k+'.stl'))
        assert old['setup']['tolerance']==now['setup']['tolerance']
        assert now['cad_samples']['mesh']==old['cad_samples']['mesh']
        assert now['cad_samples']['step']==old['cad_samples']['step']
        cycles=now['cycles']
        assert all(c['rewind'] and c['removed_before']==c['removed_after'] for c in cycles)
        summary['events']+=len(cycles)
        summary['samples']+=sum(c['samples'] for c in cycles)
        grids={i:now[i]['solid'] for i in ['base','fine']}
        grids.update({i:now['lateral'][i] for i in 'xy'})
        for grid in grids.values():
            grid.pop('map',None)
        for i in ['base','fine']:
            assert not now[i]['alarm'] and now[i]['support']['bodies']==1
            assert not now[i]['support']['unsupported'] and not now[i]['support']['loose']
        step=now['cad_samples']
        step.pop('values')
        summary['cases'][k]=dict(name=PARTS[k][0],code_hash=now['code_hash'],step=step,grids=grids,
            total=now['base']['time'],segments=now['segments'],cycles=cycles,export=now['export'],
            limits=now['setup']['tolerance'],tools=now['setup']['tools'],updated=k in REVISED,
            old=dict(volume=old['base']['solid']['residual_mm3'],excess=old['cad_samples']['excess'],
                     unresolved=old['cad_samples']['unresolved'],total=old['base']['time']))
        def png(p):
            return 'data:image/png;base64,'+base64.b64encode(p.read_bytes()).decode()
        media[k]=dict(before=png(BASE/(k+'.png')),after=png(OUT/'after'/(k+'.png')),
                      raw=png(OUT/'after'/(k+'-raw.png')),
                      cad=png(OUT/'after'/(k+'-cad.png')),
                      xz=read(OUT/'after'/(k+'-xz.json')),yz=read(OUT/'after'/(k+'-yz.json')))
    assert summary['events']==39 and summary['samples']==4680
    json_save(OUT/'summary.json',summary)
    html=(HERE/'sections.html').read_text('utf8').replace('/*DATA*/',json.dumps(summary,ensure_ascii=False))
    html=html.replace('/*MEDIA*/',json.dumps(media,ensure_ascii=False,separators=(',',':')))
    (OUT/'index.html').write_text(html,encoding='utf8')
    for a,b in [('index.html','七件加工对比.html'),('summary.json','七件验收记录.json')]:
        shutil.copyfile(OUT/a,APP/b)
    shutil.copytree(ROOT/'build/AXIS-CNC-v5.9.0/对照试件',APP/'对照试件',dirs_exist_ok=True)
    (APP/'使用说明.txt').write_text("""AXIS 5.10.0  /  Windows x64 离线铣削仿真

解压后在原目录运行 cnc.exe，保留所有动态库及 data 目录。例程回放无需安装 FreeCAD。
零件库 → 分流式扭叶叶轮 → 报告 → 实料剖面，可逐列查看叶道内部。
也可以执行 cnc.exe --section=impeller 或 cnc.exe --section=barrel，自动完成一次全程校验后打开剖面。
切换 XZ / YZ，拖动滑块或逐层移动，点选剖面内的列，滚轮缩放，拖动平移。
实料按 Z 向材料网格显示。橙色余料和红色缺料包含公差内差值。独立侧向复算请回到报告。
底部「换刀回放」可单独查看主轴、刀柄和八位刀库交接。空格暂停或继续。

七件加工对比.html 可离线查看各工件实际去料、旧版、CAD 与两张终态剖面。
三件重编刀路的工件仍有超差区域。冷板通过两档 Z 向和 X、Y 方向网格以及本次 STEP 测点。
结果为离线几何仿真，未标定装夹、刀具挠曲、主轴或机床误差。请勿用于实机放行。
""",encoding='utf-8-sig')
    archive=APP.parent/(APP.name+'.zip')
    with zipfile.ZipFile(archive,'w',zipfile.ZIP_DEFLATED,compresslevel=5) as z:
        for p in sorted(APP.rglob('*')):
            if p.is_file() and 'log' not in p.relative_to(APP).parts:
                z.write(p,p.relative_to(APP.parent))
    print(archive,archive.stat().st_size,digest(archive),len(z.namelist()),flush=True)
    check_package('5.10.0','axis510','七件验收记录.json')


if __name__=='__main__':
    pack()
    stock_archive()
