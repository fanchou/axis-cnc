"""Build a portable offline report and verify the archived builds against the measured production data."""
import FreeCAD
from concurrent.futures import ThreadPoolExecutor
import csv, sys, base64, subprocess, tempfile, json, zipfile
from pathlib import Path
from verify_axis522 import audit_record,check_selection,PARTS, PREV, ROOT, APP, DLL, OUT, KEYS, Replay, read, json_save, program_hash, digest, project, folder

ORDER=['impeller','bowl','saddle','barrel','yoke','rocker','gear','rose','plate','step','seat']
assert set(ORDER)==set(KEYS)
ARCHIVE=APP.parent/(APP.name+'.zip')
HERE=Path(__file__).resolve().parent
GUIDE="""AXIS 5.22.0  /  Windows x64

解压整个文件夹，运行 cnc.exe。双击 五轴验收.html 可以离线查看逐件结果。
在「零件库」选择分流式扭叶叶轮，保持「优化工序」开启。加载「试切工程」目录下的同名工程也可复现本版结果。
叶轮沿用原有 8 个刀位。轮毂深部、叶片背面和变角清根经过双网格选刀与连续扫掠复核。打开验收报告可回放补切联动段。叶轮仍未通过整件几何验收。
报告出现静挠度警告时，可以点击「预演按负载降速」。请检查机时、刀具刚度和最低进给后再采用，也可回到报告撤销。叶轮工程已应用降速。
精修复测与 5.21 使用相同目标 CAD、毛坯、装夹和公差。请在报告中逐件查看余料、缺料、模拟机时及未通过的检查。验收数据目录中的 STEP-probes.csv 给出所有测点的坐标、法向及两版偏差。偏差为正表示有余料，负值表示缺料，空值表示未解。
新导入的工件在球刀精加工中可以开启「按几何自动精修」。等截面件沿母线走刀，一般曲面追加正交精修。精修会增加计算量及加工机时，建议先小范围试算。
零件库的「优化工序」使用预先生成并经过回放的刀路。选择关闭可查看原始程序。配套工程文件可直接复现这一版的结果。
在「打开」中选择「试切工程 · 偏心球窝 · 五轴随形」，点播放条的「A/C 轴观察」→「观看五轴联动」，从加工舱看真实转位。
运行综合验收，在「刀轴运动」中点「回放最大去料所在的联动段」，从刀尖视角重放有实际去料的行程。
关键段模式在高速播放时保留各类旋转动作的首次和最长一段。可切换为每段或关闭，换刀保护单独控制。
「试切工程」有全部 11 件 .axis 工程，在「打开」→「打开仿真工程」加载。配套 STEP 原件位于 CAD 目录。
导入实体或余料补切时可启用随形刀轴。重新生成 STEP 工艺需要本机 FreeCAD Python。随包工程回放无此依赖。
时间、轴速、加速度、负载与去料来自离线模型。曲面残高目标依平面球刀几何限制行距。X、Y、Z、加密、法向与 STEP 各自保留结果。
离线仿真未做实机控制器和实物尺寸标定。请勿将仿真程序直接用于机床。
"""

def pic(stem,root=OUT):
    raw=(root/(stem+'.png')).read_bytes()
    assert raw[:4]==b'\x89PNG'
    return 'data:image/png;base64,'+base64.b64encode(raw).decode('ascii')

def probe_map(k,r,previous):
    base=ROOT/'reports/precision/step' if k in PARTS else folder(k).parents[1]/'probes'
    m=read(base/(k+'.json'))
    assert m['mesh']==r['step']['mesh'] and m['step']==r['step']['step']
    assert len(m['rows'])==len(previous['probes'])==len(r['probes'])
    lim=r['setup']['tolerance']
    for i,(row,prior,v) in enumerate(zip(m['rows'],previous['probes'],r['probes']),1):
        status='未解' if v is None else ('余料超差' if v>lim['left_mm'] else
            '缺料超差' if v< -lim['over_mm'] else '带内')
        yield [k,r['source']['title'],i,*row,prior,v,status]

def row(k,engine):
    r=read(OUT/(k+'.json'))
    assert r['key']==k and r['engine']==engine and digest(project(k))==r['project']
    audit_record(r)
    old=read(PREV/(k+'.json'))
    prior=old['report']
    assert r['source']['code']==old['hash'] and r['step']['step']==old['step']['step']
    assert old['setup']['tolerance']==r['setup']['tolerance']
    v=r['report']
    assert not v['alarm'] and not v['refine']['alarm'] and not v['unavailable']
    z=v['solid']
    st=r['step']
    t=r['timeline']
    a=v['rotary']
    tol=r['setup']['tolerance']
    grid=[]
    for axis,label in [(z,'Z 主网格'),(v['adaptive'],'Z 局部加密')]:
        grid.append([label,axis['high'],axis['deep'],axis['max_left']])
    sides=[]
    for key in 'xy':
        q=v['lateral'][key]
        f=q['refined']
        grid.extend([[key.upper()+' 侧向',q['high'],q['deep'],q['max_left']],
            [key.upper()+' 局部加密',f['high'],f['deep'],max((w['max_left'] for w in f['windows']),default=0)]])
        sides.append(dict(max=q['max_left'],over=q['max_over'],at=q['left_at']))
    bands=[v['surface_band'],v['lateral']['x']['surface_band'],v['lateral']['y']['surface_band']]
    before=dict(ok=prior['qualified'],time=old['total'],segments=old['segments'],hash=old['hash'],
        left=prior['solid']['residual_mm3'],missing=prior['solid']['missing_mm3'],
        fine=prior['refine']['solid']['residual_mm3'],step=old['step']['high']+old['step']['deep'],
        unknown=old['step']['unresolved'],rays=[[q['high'],q['deep']] for q in (
            prior['solid'],prior['adaptive'],prior['lateral']['x'],prior['lateral']['x']['refined'],
            prior['lateral']['y'],prior['lateral']['y']['refined'])])
    assert not before['ok'] or v['qualified']
    assert not v['qualified'] or not (st['high']+st['deep']+st['unresolved'])
    failures=[p[2:] for p in probe_map(k,r,old) if p[-1]!='带内']
    failures.sort(key=lambda p:-abs(p[-2] or 0))
    assert len(failures)==st['high']+st['deep']+st['unresolved']
    return dict(failures=failures,before=before,missing=z['missing_mm3'],band=bands,name=r['source']['title'],key=k,ok=v['qualified'],segments=r['segments'],tools=r['tools'],
        total=r['total'],changes=r['changes'],rotation=t['seconds'][2],seconds=t['seconds'][3],
        joint=t['joint'],engaged=a['engaged_segments'],volume=a['joint_removed_mm3'],left=z['residual_mm3'],
        fine=v['refine']['solid']['residual_mm3'],sides=sides,grid=grid,tol=[tol['left_mm'],tol['over_mm']],
        points=st['points'],high=st['high'],deep=st['deep'],unknown=st['unresolved'],hash=r['hash'],
        delta=z['residual_mm3']-r['source']['left'])

def report():
    engine=digest(DLL)
    rows=[row(k,engine) for k in ORDER]
    with (OUT/'STEP-probes.csv').open('w',encoding='utf-8-sig',newline='') as dest:
        writer=csv.writer(dest)
        writer.writerow(['标识','工件','点号','STEP面号','X_mm','Y_mm','Z_mm','NX','NY','NZ','5.21偏差_mm','5.22偏差_mm','5.22判定'])
        for k in ORDER:writer.writerows(probe_map(k,read(OUT/(k+'.json')),read(PREV/(k+'.json'))))
    g=read(OUT/'bowl-radial.json')
    assert g['engine']==engine and g['hash']==next(r['hash'] for r in rows if r['key']=='bowl')
    assert len(g.pop('samples'))==g['points']==4096
    frames=read(OUT/'bowl.json')['timeline']['sample']
    assert len(frames)==9 and all(a['removed']<=b['removed'] for a,b in zip(frames,frames[1:]))
    zones=read(OUT/'zones.json')
    imp=rows[0]
    result=read(OUT/'impeller.json')
    prior=read(PREV/'impeller.json')
    route=result['report']['routing']
    assert route['sweep']['passed']
    check_selection(route['stages'])
    timing=dict(prior_um=prior['report']['process']['flex_um'],after_um=result['report']['process']['flex_um'])
    normal=[{k:r['report']['normal'][k] for k in ('high','unresolved','deep','measured')} for r in (prior,result)]
    sections=[read(OUT/('hub-'+k+'.json')) for k in ('before','after')]
    for record,ref in zip(sections,[prior,result]):
        assert record['sha']==ref['engine'] and record['hash']==ref['hash']
        assert record['residual']==ref['report']['solid']['residual_mm3']
    for a,b in zip(*[t['rows'] for t in sections]):
        assert a['y']==b['y'] and len(a['cells'])==len(b['cells'])==88
    for name,r in [('after',imp),('before',imp['before'])]:
        assert zones[name]['program']==r['hash'] and abs(sum(zones[name]['rings'])-r['left'])<.0001
        assert len(zones['edges'])==len(zones[name]['deck'])+1
    assert zones['after']['engine']==engine
    joint=read(OUT/'engagement.json')
    bound=read(OUT/'ball-limits.json')
    assert joint['sha']==engine and joint['hash']==imp['hash'] and joint['peak']==route['peak']
    assert joint['frames'][-1]['removed']>joint['frames'][0]['removed']
    assert len(joint['frames'])==9 and bound['step']==result['step']['step']
    selector=read(OUT/'selector-check.json')
    assert selector['engine']==engine and not selector['blocked']['passed'] and selector['stock_unchanged']
    for record in route['stages']:
        pick=next(t for t in record['options'] if t['tool']==record['selected'])
        assert pick['sweep']['passed'] and max(pick['flex_um'])<=48.
        assert min(pick['removed'])==max(min(t['removed']) for t in record['options'] if not t['reject'])
    assert set(x[0] for x in imp['failures'])=={x['probe'] for x in bound['tests'] if x['tool']==8 and x['blocked']}
    data=dict(joint=joint,bound=bound,cases=rows,gauge=g,frames=frames,engine=engine,zones=zones,feed=timing,routing=route,sections=sections,normal=normal)
    json_save(OUT/'summary.json',data)
    for i,f in enumerate(frames):f.update(machine=pic('rotary-'+str(i)),contact=pic('contact-'+str(i)))
    for i,f in enumerate(joint['frames']):f.update(machine=pic('joint-'+str(i)),contact=pic('tip-'+str(i)))
    for r in rows:
        r['pic']=pic(r['key'])
        r['before']['pic']=pic(r['key'],PREV) if r['hash']!=r['before']['hash'] else r['pic']
    template=(HERE/'report522.html').read_text(encoding='utf8')
    payload=json.dumps(data,ensure_ascii=False,separators=(',',':'),allow_nan=False).replace('<',r'\u003c')
    (OUT/'index.html').write_text(template.replace('__DATA__',payload),encoding='utf8')
    print('report',len(rows),[r['key'] for r in rows if r['ok']],sum(r['points'] for r in rows),flush=True)
    return rows

def package(rows):
    prefix=APP.name+'/'
    trial=ARCHIVE.with_suffix('.testing.zip')
    with zipfile.ZipFile(trial,'w',zipfile.ZIP_DEFLATED,compresslevel=5) as z:
        for f in sorted(APP.rglob('*')):
            if f.is_file() and 'log' not in f.relative_to(APP).parts:
                z.write(f,prefix+f.relative_to(APP).as_posix())
        z.writestr(prefix+'使用说明.txt',GUIDE.encode('utf-8-sig'))
        z.write(OUT/'index.html',prefix+'五轴验收.html')
        z.write(OUT/'STEP-probes.csv',prefix+'验收数据/STEP-probes.csv')
        for name in ('bowl-radial','summary','zones','selection','deck','resize','hub-before','hub-after','ball-limits','engagement','selector-check',*KEYS):
            z.write(OUT/(name+'.json'),prefix+'验收数据/'+name+'.json')
        for r in rows:
            k=r['key']
            z.write(project(k),prefix+'试切工程/'+r['name']+'.axis')
            z.write(folder(k)/(k+'.step'),prefix+'CAD/'+r['name']+'.step')
    print('built',trial.stat().st_size,flush=True)
    # The validation process owns the mapped DLL. Let it exit before cleanup.
    with zipfile.ZipFile(trial) as z, tempfile.TemporaryDirectory(prefix='axis522-') as tmp:
        assert z.testzip() is None and len(z.namelist())==len(set(z.namelist()))
        z.extractall(tmp)
        p=Path(tmp)/APP.name
        for f in APP.rglob('*'):
            if f.is_file() and 'log' not in f.relative_to(APP).parts:
                assert digest(p/f.relative_to(APP))==digest(f)
        assert digest(p/'五轴验收.html')==digest(OUT/'index.html')
        assert digest(p/'验收数据/STEP-probes.csv')==digest(OUT/'STEP-probes.csv')
        def batch(keys):
            subprocess.run([sys.executable,'-B','-u',str(Path(__file__).resolve()),'--replay',str(p),*keys],check=True)
            return read(p.parent/(keys[0]+'.json'))
        groups=[['impeller'],['barrel'],['bowl','yoke','saddle'],['rose','gear','plate','rocker','seat','step']]
        results={}
        with ThreadPoolExecutor(max_workers=len(groups)) as pool:
            for group in pool.map(batch,groups):
                results.update(group)
        assert len(results)==len(rows) and set(results)==set(KEYS)
        json_save(OUT/'package-check.json',dict(engine=digest(DLL),cases=results))
    trial.replace(ARCHIVE)
    sha=digest(ARCHIVE)
    ARCHIVE.with_suffix('.zip.sha256').write_text(sha+'  '+ARCHIVE.name+'\n',encoding='ascii')
    print('verified',ARCHIVE.name,sha,flush=True)

def replay(app,keys):
    summary=read(app/'验收数据/summary.json')
    engine=app/'cnc_engine.dll'
    assert summary['engine']==digest(engine)
    result={}
    for r in summary['cases']:
        k=r['key']
        if k not in keys:continue
        report=read(app/'验收数据'/(k+'.json'))
        ref=report['report']
        file=app/'试切工程'/(r['name']+'.axis')
        assert digest(file)==report['project'] and digest(app/'CAD'/(r['name']+'.step'))==report['step']['step']
        a=Replay(engine)
        try:
            j=a(op='load',**read(file))
            assert program_hash(j)==report['hash'] and j['segments']==r['segments']
            assert j['timeline']['seconds']==report['timeline']['seconds']
            assert j['timeline']['joint_segments']==r['joint']
            v=a(op='inspect_all')
            assert not v['alarm'] and abs(v['time']-j['total'])<.001
            for field in ('solid','normal','support','removed','surface_band','qualified','adaptive','rotary','unavailable','process','routing'):
                assert v[field]==ref[field],(k,field)
            for axis in 'xy':
                assert v['lateral'][axis]==ref['lateral'][axis],(k,axis)
            for field in ('alarm','support','solid'):
                assert v['refine'][field]==ref['refine'][field],(k,field)
            result[k]=dict(qualified=v['qualified'],program=report['hash'],segments=r['segments'],removed=v['removed'],
                residual=v['solid']['residual_mm3'],rotary=j['timeline']['seconds'],alarm=v['alarm'])
            print('zip replay',k,r['segments'],round(v['removed'],5),flush=True)
        finally:a.close()
    assert set(result)==set(keys)
    json_save(app.parent/(keys[0]+'.json'),result)

if __name__=='__main__':
    if '--replay' in sys.argv:replay(Path(sys.argv[2]),sys.argv[3:])
    else:
        rows=report()
        if '--report' not in sys.argv:package(rows)
