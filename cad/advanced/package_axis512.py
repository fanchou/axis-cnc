"""Assemble the offline comparison and check every staged file against its ZIP entry."""
import base64
import hashlib
import json
import shutil
import zipfile
from pathlib import Path
from verify_axis512 import APP, DLL, BASE, OUT, LIVE, Replay, read, json_save, digest
from plan_axis511 import DLL as OLD
from check_axis58_package import check_cuts

NAMES={'rocker':'三支点轻量化摇臂','plate':'蛇形流道冷板','gear':'腹板式渐开线齿轮',
       'yoke':'双耳回转支座','rose':'整料黄铜玫瑰','barrel':'闭槽圆柱凸轮','impeller':'分流式扭叶叶轮'}


def image(name):
    return 'data:image/png;base64,'+base64.b64encode((OUT/(name+'.png')).read_bytes()).decode()


def report():
    metrics=read(OUT/'edges.json')
    results=read(OUT/'cases.json')
    speed=read(OUT/'performance.json')
    assert metrics['engine']==speed['engine']==results['engine']==digest(DLL)
    assert results['previous']==speed['previous']==digest(OLD)
    assert set(NAMES)==set(results['cases'])
    assert metrics['surface']['sha']==digest(OUT/'surface.stl')
    assert metrics['raw']['sha']==digest(OUT/'raw.stl')
    assert not any(metrics['end_topology'].values())
    for k,row in results['cases'].items():
        assert not row['alarm'] and row['same_solid']
        assert row['raw']==read(BASE/'checked'/(k+'.json'))['export']['sha256']
    record=dict(metrics=metrics,cases=results['cases'],performance=speed['frames'],previous=results['previous'])
    json_save(OUT/'summary.json',record)
    pictures={prefix+k:image(prefix+k) for prefix in ('','old-') for k in ('front','end','boss','live')}
    pictures.update({'case-'+k:image('case-'+k) for k in NAMES})
    data=json.dumps(dict(record,names=NAMES,images=pictures),ensure_ascii=False,allow_nan=False)
    template=Path(__file__).with_name('axis512.html').read_text(encoding='utf8')
    html=template.replace('__AXIS_DATA__',data)
    (OUT/'index.html').write_text(html,encoding='utf8')


def package():
    report()
    assert (APP/'cnc.exe').exists()
    for folder in ('补切工程','对照试件'):
        shutil.copytree(OLD.parent/folder,APP/folder,dirs_exist_ok=True)
    assert sorted(digest(f) for f in (APP/'补切工程').glob('*.axis'))==sorted(
        digest(f) for f in (BASE/'projects').glob('*.axis'))
    shutil.copyfile(OUT/'index.html',APP/'边缘重建对照.html')
    shutil.copyfile(OUT/'summary.json',APP/'边缘与七件复核.json')
    notes=(OLD.parent/'使用说明.txt').read_text(encoding='utf8').replace('5.11.0','5.12.0')
    notes=notes.replace('七件补切对照.html 可离线查看前后对照与剖面。','边缘重建对照.html 可离线拖动比较两版图像。')
    notes=notes.replace('从「零件库」','''打开「补切工程」中的「三支点轻量化摇臂.axis」，关闭「机床」显示，拖动进度到末尾查看侧壁。
默认视图会按已执行的刀路重建轮廓。切换「原始网格」可核对采样数据。
「保存」里可以导出重建轮廓 STL 或原始网格 STL。测量、偏差和验收使用原始材料网格。
重建仅用于检查外形，网格间距和实际加工参数保持不变。球刀清根和未切到的地方仍可能看到细纹。
首次跳转到大型工件末尾需要重算前序刀路，请等待画面刷新。

从「零件库」''')
    (APP/'使用说明.txt').write_text(notes,encoding='utf8')
    artifact=APP.parent/(APP.name+'.zip')
    files=[f for f in sorted(APP.rglob('*')) if f.is_file() and 'log' not in f.relative_to(APP).parts]
    with zipfile.ZipFile(artifact,'w',zipfile.ZIP_DEFLATED,compresslevel=6) as z:
        for f in files:
            z.write(f,f.relative_to(APP.parent).as_posix())
    with zipfile.ZipFile(artifact) as z:
        assert len(z.infolist())==len(files)
        for f in files:
            with z.open(f.relative_to(APP.parent).as_posix()) as src:
                assert hashlib.file_digest(src,'sha256').hexdigest()==digest(f),f
        tmp=APP.parent/'axis512'
        tmp.mkdir(exist_ok=True)
        engine=tmp/'unpacked.dll'
        engine.write_bytes(z.read(APP.name+'/cnc_engine.dll'))
        project=json.loads(z.read(APP.name+'/补切工程/三支点轻量化摇臂.axis'))
    assert digest(engine)==digest(DLL)
    check=dict(file=artifact.name,files=len(files),bytes=artifact.stat().st_size,sha256=digest(artifact),dll=digest(DLL))
    a=Replay(engine)
    try:
        check['cuts']=check_cuts(a)
        job=a(op='load',**project)
        assert not a(op='verify')['alarm']
        for t in (job['total'],LIVE,LIVE+.04,LIVE):
            assert a.render(a.ptr,2752,1174,t,.31,.51,1.52,32)
            assert not a.dll.cnc_data(a.ptr)[22]
        sample=tmp/'unpacked.stl'
        result=a(op='export',path=str(sample),surface=True,time=LIVE)
        check['surface']=digest(sample)
        assert result['surface'] and check['surface']==digest(OUT/'surface.stl')
        sample.unlink()
    finally:
        a.close()
    json_save(OUT/'package-check.json',check)
    print(check,flush=True)


if __name__=='__main__':
    package()
