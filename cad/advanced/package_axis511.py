"""Assemble the portable app and report from re-opened, verified projects."""
import base64
import json
import shutil
import sys
import zipfile
from pathlib import Path

from plan_axis511 import BASE, DLL, OUT, ROOT, Replay, digest, json_save, read, program_hash
from package_axis510 import stock_archive
from report_precision import PARTS
from check_axis58_package import check_package

APP=DLL.parent
HERE=Path(__file__).resolve().parent
CHECKED=OUT/'checked'
NOTES={
    'rocker':'球刀倾斜 20° 清理筋条和减重腔。STEP 余量超差点从 21 减至 11，背面仍有余料。',
    'yoke':'6 个原先未判定的测点现在都可测，均为余量超差。另有 4 个原超差点恢复到限值内，剩余 26 个超差点。',
    'impeller':'沿 A22°、C60° 补切叶道，沿用刀库 T4。加密网格排除了会影响支撑的路径，叶背仍有大面积遮挡。',
    'barrel':'固定 A35°、C120° 处理一侧可达区域。伸出 80 mm 的 Ø3 球刀只做几何可达性试验，闭槽内部仍有余量。',
    'gear':'补切后余料减少不足 1%，STEP 超差点仅减少 1 个。当前刀具和方向的收益很小。',
    'plate':'冷板的四组网格和 STEP 测点通过本次抽检。未追加刀路，保留预制坯与原程序。',
    'rose':'整块黄铜双面加工。两档 Z 向网格和 STEP 测点均通过，侧向仍有缺料超差，X 向 23 列、Y 向 28 列。未追加刀路。',
}


def png(path):
    return 'data:image/png;base64,'+base64.b64encode(path.read_bytes()).decode()


def collect():
    engine=digest(DLL)
    assert engine==digest(ROOT/'native/target/release/cnc_engine.dll')
    assert digest(APP/'data/flutter_assets/cad/advanced/solid_cam.py')==digest(HERE/'solid_cam.py')
    data=dict(engine=engine,cases={},events=0,samples=0)
    media={}
    for k,note in NOTES.items():
        old=read(BASE/(k+'.json'))
        proposed=read(OUT/'after'/(k+'.json'))
        now=read(CHECKED/(k+'.json'))
        assert proposed['sha']==now['sha']==engine
        assert proposed['code_hash']==old['code_hash']
        assert now['code_hash']==proposed.get('proposed_code',old['code_hash'])
        assert now['export']['sha256']==digest(CHECKED/(k+'.stl'))
        assert now['setup']['tolerance']==old['setup']['tolerance']
        assert now['cad_samples']['mesh']==old['cad_samples']['mesh']
        assert now['cad_samples']['step']==old['cad_samples']['step']
        grids={i:now[i]['solid'] for i in ('base','fine')}
        grids.update({i:now['lateral'][i] for i in 'xy'})
        for i in ['base','fine']:
            assert not now[i]['alarm'] and now[i]['support']['bodies']==1
            assert not now[i]['support']['unsupported'] and not now[i]['support']['loose']
        rest=None
        if 'plan' in proposed:
            p=proposed['plan']
            assert grids['base']==p['after'] and grids['fine']==p['fine']['after']
            assert all(g['deep']==0 for g in grids.values())
            filename=k+'.axis'
            assert digest(OUT/'projects'/filename)==proposed['project']
            rest={i:p[i] for i in ['tool','gain','seconds','start','segments','strokes','cycles','blocked','light','omitted','reason']}
            rest.update(options=proposed['options'],project=proposed['project'],path='projects/'+filename)
        for g in grids.values():
            g.pop('map',None)
        step=now['cad_samples']
        left=now['setup']['tolerance']['left_mm']
        readings=list(zip(old['cad_samples']['values'],step.pop('values'),strict=True))
        assert not any(x is not None and x<=left and y is not None and y>left for x,y in readings)
        step['newly_resolved']=sum(x is None and y is not None for x,y in readings)
        step['newly_within']=sum(x is not None and x>left and y is not None and y<=left for x,y in readings)
        cycles=now['cycles']
        assert all(c['rewind'] and c['removed_before']==c['removed_after'] for c in cycles)
        data['events']+=len(cycles)
        data['samples']+=sum(c['samples'] for c in cycles)
        data['cases'][k]=dict(name=PARTS[k][0],note=note,code_hash=old['code_hash'],final_hash=now['code_hash'],
            step=step,grids=grids,total=now['base']['time'],segments=now['segments'],cycles=cycles,
            export=now['export'],limits=now['setup']['tolerance'],tools=now['setup']['tools'],updated=rest is not None,
            rest=rest,old=dict(volume=old['base']['solid']['residual_mm3'],fine=old['fine']['solid']['residual_mm3'],
                excess=old['cad_samples']['excess'],unresolved=old['cad_samples']['unresolved'],total=old['base']['time']))
        media[k]=dict(before=png(BASE/(k+'.png')),after=png(CHECKED/(k+'.png')),
            cad=png(CHECKED/(k+'-cad.png')),raw=png(CHECKED/(k+'-raw.png')),
            xz=read(CHECKED/(k+'-xz.json')),yz=read(CHECKED/(k+'-yz.json')))
    assert data['events']==44 and data['samples']==5280
    assert data['cases']['yoke']['step']['newly_within']==4
    return data,media


def pack():
    data,media=collect()
    html=(HERE/'sections.html').read_text('utf8')
    html=html.replace('5.10','5.11').replace('5.9','5.10').replace('七件加工对照','七件补切对照')
    html=html.replace("let key='impeller'","let key='rocker'")
    html=html.replace('/*MEDIA*/',json.dumps(media,ensure_ascii=False,separators=(',',':')))
    for directory,page,record,project_dir in [(OUT,'index.html','summary.json','projects'),
            (APP,'七件补切对照.html','七件验收记录.json','补切工程')]:
        for key,c in data['cases'].items():
            if r:=c['rest']:
                src=OUT/'projects'/(key+'.axis')
                dst=directory/project_dir/(key+'.axis' if directory==OUT else c['name']+'.axis')
                if dst!=src:
                    dst.parent.mkdir(parents=True,exist_ok=True)
                    shutil.copyfile(src,dst)
                assert digest(dst)==r['project']
                r['path']=dst.relative_to(directory).as_posix()
        json_save(directory/record,data)
        (directory/page).write_text(html.replace('/*DATA*/',json.dumps(data,ensure_ascii=False)),encoding='utf8')
    shutil.copytree(ROOT/'build/AXIS-CNC-v5.10.0/对照试件',APP/'对照试件',dirs_exist_ok=True)
    (APP/'使用说明.txt').write_text("""AXIS 5.11.0  /  Windows x64 离线五轴铣削仿真

解压后运行 cnc.exe，保持 data 和动态库位于原目录。播放已保存的工程无需安装 FreeCAD。
从「零件库」选择三支点轻量化摇臂，打开「报告 → 余料补切」。也可以运行 cnc.exe --rest=rocker。
检查球刀尺寸、行距和 A/C 分度，点击「预演补切」查看两档网格的余料变化。
「追加到程序」会停在新增工序起点，播放可看到换刀和切削。报告中可撤销最近一次补切。
查看「实料剖面」和独立侧向复算，确认余料、缺料和工件支撑情况。保存前请保留原工程副本。

「补切工程」内五个 .axis 工程已含 CAD 目标与完整仿真刀路，在软件中打开工程即可重放。
「对照试件」保留六个开粗、精修及漏铣对照。七件补切对照.html 可离线查看前后对照与剖面。
冷板通过本次抽检，其余六件仍有超差。余料减少并不表示加工合格。
球刀每次补切使用一个固定分度姿态。未标定机床、装夹、刀具挠曲、振动与磨损。
长悬伸刀具只用于几何试验。所有工程与参数仅供离线仿真，请勿用于实机放行。
""",encoding='utf-8-sig')
    archive=APP.parent/(APP.name+'.zip')
    with zipfile.ZipFile(archive,'w',zipfile.ZIP_DEFLATED,compresslevel=5) as z:
        for f in sorted(APP.rglob('*')):
            if f.is_file() and 'log' not in f.relative_to(APP).parts:
                z.write(f,f.relative_to(APP.parent))
    print(archive,archive.stat().st_size,digest(archive),flush=True)


def check():
    check_package('5.11.0','axis511','七件验收记录.json')
    extracted=ROOT/'build/axis511/archive-check'/APP.name
    results=read(OUT/'package-check.json')
    results['projects']={}
    axis=Replay(extracted/'cnc_engine.dll')
    try:
        for k,c in read(extracted/'七件验收记录.json')['cases'].items():
            if not c['rest']:
                continue
            file=extracted/c['rest']['path']
            assert file.stat().st_size<=78_000_000 and digest(file)==c['rest']['project']
            job=axis(op='load',**read(file))
            assert program_hash(job)==c['final_hash'] and len(job['changes'])==len(c['cycles'])
            v=axis(op='verify')
            assert not v['alarm'] and v['solid']==read(CHECKED/(k+'.json'))['base']['solid']
            results['projects'][k]=v['solid']['residual_mm3']
            print(k,'verified',results['projects'][k],flush=True)
    finally:
        axis.close()
    assert len(results['projects'])==5
    json_save(OUT/'package-check.json',results)


if __name__=='__main__':
    pack()
    check()
    if '--skip-stl' not in sys.argv:
        stock_archive(OUT,'checked')
