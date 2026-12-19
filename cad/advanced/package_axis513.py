"""Assemble the self-contained comparison and recheck the engine inside the ZIP."""
import base64
import hashlib
import json
import shutil
import zipfile
from pathlib import Path
from verify_axis513 import (APP, DLL, OUT, PREVIOUS, PRIOR, STAGE, LIVE, Replay, read, digest,
                           json_save, frame, compare_pose, png)
from package_axis512 import NAMES, BASE, check_cuts


def report():
    metrics=read(OUT/'edges.json')
    tests=read(OUT/'cases.json')
    speed=read(OUT/'performance.json')
    assert metrics['engine']==tests['engine']==speed['engine']==digest(DLL)
    assert metrics['baseline']==tests['baseline']==speed['baseline']==digest(PREVIOUS)
    assert set(tests['cases'])==set(NAMES)
    baseline=read(PRIOR/'cases.json')['cases']
    for k,r in tests['cases'].items():
        assert r['same_solid'] and not r['alarm']
        assert all(r[field]==baseline[k][field] for field in ('raw','support','code','triangles'))
    record=dict(metrics=metrics,cases=tests['cases'],performance=speed['frames'])
    json_save(OUT/'summary.json',record)
    keys=['normal-old','normal-live','normal-4','wide-old','wide-4']+['case-'+k for k in NAMES]
    images={k:'data:image/png;base64,'+base64.b64encode((OUT/(k+'.png')).read_bytes()).decode() for k in keys}
    payload=json.dumps(dict(record,names=NAMES,images=images),ensure_ascii=False,allow_nan=False)
    template=Path(__file__).with_name('axis513.html').read_text(encoding='utf8')
    assert template.count('__AXIS_DATA__')==1
    (OUT/'index.html').write_text(template.replace('__AXIS_DATA__',payload),encoding='utf8')


def stage():
    assert (APP/'cnc.exe').exists()
    for folder in ('补切工程','对照试件'):
        shutil.copytree(PREVIOUS.parent/folder,APP/folder,dirs_exist_ok=True)
    assert sorted(digest(f) for f in (APP/'补切工程').glob('*.axis'))==sorted(
        digest(f) for f in (BASE/'projects').glob('*.axis'))
    shutil.copyfile(OUT/'index.html',APP/'抗锯齿对照.html')
    shutil.copyfile(OUT/'summary.json',APP/'画质与七件复核.json')
    shutil.copyfile(PREVIOUS.parent/'边缘重建对照.html',APP/'边缘重建对照.html')
    notes=(PREVIOUS.parent/'使用说明.txt').read_text(encoding='utf8').replace('5.12.0','5.13.0')
    notes=notes.replace('打开「补切工程」','''
在「零件库」选择三支点轻量化摇臂，切到「工位」，将时间拖到末尾。看左侧长直边和右侧外直边。
底部 HQ 图标可切换画质。默认「自适应」按耗时调整播放画质，停稳 180 毫秒后分四轮细化。
「清晰优先」固定视口分辨率。小窗口可在运动时实时超采样，超宽屏保留 4× MSAA 并在静止时细化。
「流畅优先」保留动态分辨率和 4× MSAA，关闭额外采样。可在同一视角切换并观察差异。
测量、原始网格和偏差着色不叠加超采样。显示优化不改变加工结果。
抗锯齿对照.html 可离线放大查看同一视角，并核对七件的原始 STL 校验值和播放耗时。

打开「补切工程」''')
    (APP/'使用说明.txt').write_text(notes,encoding='utf8')


def package():
    report()
    stage()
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
        tmp=APP.parent/'axis513'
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
        v=a(op='verify')
        assert not v['alarm'] and v['removed']==read(OUT/'cases.json')['cases']['rocker']['removed']
        job=a(op='workpiece',key='rocker')
        t=job['total']
        for i,flag in enumerate((0,LIVE,STAGE,2*STAGE,3*STAGE,4*STAGE)):
            pic,state,_=frame(a,896,648,t,533|flag)
            if i==0: pose=state
            compare_pose(pose,state)
            if i in (0,1,5):
                key={0:'old',1:'live',5:'4'}[i]
                sample=tmp/'unpacked.png'
                png(sample,896,648,pic[:648].tobytes())
                check[key]=digest(sample)
                assert check[key]==digest(OUT/f'normal-{key}.png')
                sample.unlink()
    finally:
        a.close()
    json_save(OUT/'package-check.json',check)
    print(artifact,check['files'],check['bytes'],check['sha256'],flush=True)


if __name__=='__main__':
    package()
