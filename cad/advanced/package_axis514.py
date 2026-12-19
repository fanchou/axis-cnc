"""Package the release and compare the unpacked project, engine and raw stock."""
import FreeCAD  # Initialize the embedded interpreter before other imports.
import base64
import hashlib
import json
from pathlib import Path
import shutil
import zipfile
from verify_axis514 import APP, DLL, PREV, OUT, BASE, Replay, digest, read, json_save, program_hash
from check_axis58_package import check_cuts


def report():
    result=read(OUT/'rocker.json')
    items=read(OUT/'others.json')
    external=read(OUT/'imports.json')
    assert result['engine']==items['engine']==external['engine']==digest(DLL)
    assert result['previous_engine']==digest(PREV) and len(items['cases'])==6
    assert result['after']['raw']==digest(OUT/'rocker.stl')
    assert result['after']['code']==program_hash(read(OUT/'rocker.axis'))
    assert len(external['imports'])==2
    checks=[r[k] for r in result['after']['probes'] for k in ('wall','bevel','flat')]+result['after']['rims']
    assert sum(s['n'] for s in checks)==128520 and all(s['left']==s['gouge']==0 for s in checks)
    result['baselineFine']=read(BASE/'rocker.json')['fine']['solid']['residual_mm3']
    json_save(OUT/'summary.json',dict(**result,cases=items['cases'],external=external))
    result['images']=['data:image/png;base64,'+base64.b64encode((OUT/(k+'.png')).read_bytes()).decode()
                      for k in ('before','after')]
    template=Path(__file__).with_name('axis514.html').read_text(encoding='utf8')
    html=template.replace('__AXIS_DATA__',json.dumps(result,ensure_ascii=False,allow_nan=False))
    (OUT/'index.html').write_text(html,encoding='utf8')


def stage():
    report()
    for folder in ('补切工程','对照试件'):
        shutil.copytree(PREV.parent/folder,APP/folder,dirs_exist_ok=True,
                        ignore=shutil.ignore_patterns('三支点轻量化摇臂.axis'))
    shutil.copyfile(OUT/'rocker.axis',APP/'补切工程/三支点轻量化摇臂.axis')
    for name in ('边缘重建对照.html','抗锯齿对照.html'):
        shutil.copyfile(PREV.parent/name,APP/name)
    shutil.copyfile(OUT/'index.html',APP/'凸台精修对照.html')
    shutil.copyfile(OUT/'summary.json',APP/'凸台与七件验收.json')
    notes="""AXIS 5.14.0  /  Windows x64 离线五轴铣削仿真

解压完整目录后运行 cnc.exe。重放零件库和保存的 .axis 工程无需安装 FreeCAD。

在「零件库」选择「三支点轻量化摇臂」，点击播放栏的「凸台精修」，按空格播放。
T4 精铣三个圆柱壁。第 61696 行换上 T5 后，成形刀沿每个根部和上沿各走一圈。
点击「凸台精修」可从该段起点再次播放。点击「换刀回放」可单独查看主轴交接。
打开「凸台精修对照.html」切换三处凸台，拖动滑块比较两版的去料结果。

导入 STEP 或 STL 需要带 NumPy 与 Shapely 的 FreeCAD Python。
「实体分层 CAM」识别出完整的 45° 圆形凸台根部时会显示精修开关。生成后请检查刀具表和全程校验。
整圈受阻、刃长不够或刀径不满足网格间距时会跳过。刀具为仿真定义，未核对实际库存与机床。
「补切工程」中的摇臂已更新为本版五刀程序，其余四份球刀补切工程沿用原版。
旧版摇臂的球刀分度补切在新版可能已无可达余料。请勿把旧补切直接追加到新程序上。
「对照试件」保留开粗、精修及漏铣对照。

底部 HQ 图标切换画质。自适应模式下，停稳 180 毫秒后分四轮细化。
选择「原始网格」查看材料采样。测量、验收和原始 STL 均不使用显示平滑结果。
「边缘重建对照.html」与「抗锯齿对照.html」分别记录 5.12、5.13 的历史对照。

三个凸台的局部测点通过本次抽检。整件仍有余料，尤其是背面。仅限离线仿真，禁止用于实机放行。
"""
    (APP/'使用说明.txt').write_text(notes,encoding='utf8')


def package():
    stage()
    files=[f for f in sorted(APP.rglob('*')) if f.is_file() and 'log' not in f.relative_to(APP).parts]
    output=APP.with_name(APP.name+'.zip')
    with zipfile.ZipFile(output,'w',zipfile.ZIP_DEFLATED,compresslevel=6) as z:
        for f in files:
            z.write(f,f.relative_to(APP.parent).as_posix())
    with zipfile.ZipFile(output) as z:
        assert len(z.infolist())==len(files)
        for f in files:
            with z.open(f.relative_to(APP.parent).as_posix()) as src:
                assert hashlib.file_digest(src,'sha256').hexdigest()==digest(f)
        folder=APP.parent/'axis514'
        folder.mkdir(exist_ok=True)
        binary=folder/'unpacked.dll'
        binary.write_bytes(z.read(APP.name+'/cnc_engine.dll'))
        project=json.loads(z.read(APP.name+'/补切工程/三支点轻量化摇臂.axis'))
    check=dict(file=output.name,files=len(files),bytes=output.stat().st_size,sha256=digest(output),engine=digest(binary))
    assert check['engine']==digest(DLL)
    a=Replay(binary)
    try:
        check['cuts']=check_cuts(a)
        ref=read(OUT/'rocker.json')['after']
        built=a(op='workpiece',key='rocker')
        reopened=a(op='load',**project)
        assert program_hash(built)==program_hash(reopened)==ref['code']
        v=a(op='verify')
        assert not v['alarm'] and v['solid']['residual_mm3']==ref['left']
        stl=folder/'unpacked.stl'
        a(op='export',path=str(stl),time=reopened['total'])
        check['raw']=digest(stl)
        assert check['raw']==ref['raw']
        stl.unlink()
    finally:
        a.close()
    json_save(OUT/'package-check.json',check)
    print(output,check['files'],check['sha256'])


if __name__=='__main__':
    package()
