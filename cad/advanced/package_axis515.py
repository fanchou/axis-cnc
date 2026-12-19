"""Create a self-contained Chinese inspection record and check the actual ZIP."""
import FreeCAD
from verify_axis515 import *
import base64, zipfile
APP=DLL.parent
VERSION='5.15.0'
TAG='axis515'
ENTRY=Path(__file__).resolve()
def extend_case(row, source):
    pass
KEYS=['rocker','gear','yoke','barrel','impeller','rose','plate',*EXTRA]

def summary():
    sha=digest(DLL)
    rows=[]
    for key in KEYS:
        r=read(OUT/(key+'.json'))
        assert r['engine']==sha and r['project']==digest(PROJECTS/(key+'.axis')),key
        if key in EXTRA:
            assert r['project']==digest(APP/'data/flutter_assets/cad/advanced/validation'/(key+'.axis'))
            assert r['source']['cam']==digest(APP/'data/flutter_assets/cad/advanced/solid_cam.py')
        v=r['report']
        s=v['solid']
        l=v['lateral']
        f=v['refine']['solid']
        b=v['bores']
        assert not v['alarm'] and not v['refine']['alarm'] and not v['unavailable']
        assert r['source']['left']>=s['residual_mm3']-.00001
        probes=read((OUT/'probes' if key in EXTRA else ROOT/'reports/precision/step')/(key+'.json'))
        assert probes['step']==r['step']['step'] and len(r['probes'])==len(probes['rows'])
        limit=r['setup']['tolerance']
        flags=[dict(face=p[0],xyz=p[1:4],normal=p[4:],mm=d)
               for p,d in zip(probes['rows'],r['probes'])
               if d is None or d>limit['left_mm'] or d< -limit['over_mm']]
        assert len(flags)==sum(r['step'][k] for k in ('high','deep','unresolved'))
        assert not v['qualified'] or (not flags and not r['step']['omitted_faces'])
        row=dict(key=key,title=r['source']['title'],ok=v['qualified'],before=r['source']['left'],after=s['residual_mm3'],
            step_flags=flags,engine_ms=v['ms']+v['extra_ms'],render_ms=r['render_ms'],
            left_at=s['left_at'],blocks=[l[a]['over_at'] for a in ('x','y')],
            pitch=r['setup']['pitch'],fine=f['residual_mm3'],fine_step=v['refine']['fine'],
            z=[s['high'],s['deep']],x=[l['x']['high'],l['x']['deep']],y=[l['y']['high'],l['y']['deep']],
            fine_counts=[f['high'],f['deep']],adaptive=v['adaptive'],access=s['access'],
            nc=r['hash'],project=r['project'],step=r['step'],normal=v['normal'],tools=r['tools'],
            stages=r['source'].get('proposal',{}).get('stages',[]),origin_pitch=r['source']['pitch'],
            transfer=v['transfer'],rotary=v['rotary'],bores=len(b['features']),support=v['support'],
            peak=v['process']['ratio'],flex_um=v['process']['flex_um'],flex_line=v['process']['flex_line'],
            bore_error=max([q['diameter_error_mm'] for q in b['features']]+[0.]),
            changes=r['changes'],segments=r['segments'],time=r['total'],removed=v['removed'])
        extend_case(row,r)
        rows.append(row)
    local=read(OUT/'rocker-probes.json')
    assert local['engine']==sha and local['program']==rows[0]['nc']
    rows[0]['shoulder']={k:local[k] for k in ('samples','low','high','left','deep')}
    rows[0]['outer']=local['outer']
    performance=read(OUT/'resize.json')
    assert performance['engine']==sha
    for row in rows:
        perf=performance['cases'].get(row['key'])
        if perf:
            assert perf['program']==row['nc']
            row['frames']=perf
    patches=read(OUT/'hotspots.json')
    assert patches['engine']==sha
    assert set(patches['cases'])=={row['key'] for row in rows if not row['ok']}
    for row in rows:
        patch=patches['cases'].get(row['key'])
        if not patch:continue
        assert patch['program']==row['nc'] and patch['step']==row['step']['step']
        assert len(patch['points'])==len(patch['measured'])==sum(g['count'] for g in patch['groups'])
        row['patches']=patch['groups']
    record=dict(version=VERSION,engine=sha,passed=sum(q['ok'] for q in rows),cases=rows)
    json_save(OUT/'summary.json',record)
    for q in rows:
        q['img']='data:image/png;base64,'+base64.b64encode((OUT/(q['key']+'.png')).read_bytes()).decode()
        if q.get('changed'):
            q['priorImg']='data:image/png;base64,'+base64.b64encode((OUT/(q['key']+'-prior.png')).read_bytes()).decode()
    template=Path(__file__).with_name('axis515.html').read_text(encoding='utf8')
    template=template.replace('5.15.0',VERSION,1).replace('AXIS 5.15　','AXIS '+VERSION.rsplit('.',1)[0]+'　')
    if TAG=='axis516':
        old=template.index('原库七件沿用')
        template=template[:old]+'与 5.15.0 逐件对照，固定设计、毛坯、网格、公差和 STEP 采样点。齿轮、支座、凸轮与叶轮调整工序，其余六件重放原程序。基础网格和加密网格分别比较。'+template[template.index('</p>',old):]
    (OUT/'index.html').write_text(template.replace('__DATA__',json.dumps(record,ensure_ascii=False,allow_nan=False)),encoding='utf8')
    return record

def stage(record):
    for group in ('试切工程','STEP 试件','逐件验收'):
        (APP/group).mkdir(exist_ok=True)
    for r in record['cases']:
        key=r['key']
        title=r['title']
        shutil.copyfile(PROJECTS/(key+'.axis'),APP/'试切工程'/(title+'.axis'))
        shutil.copyfile(OUT/(key+'.json'),APP/'逐件验收'/(title+'.json'))
        if key in EXTRA:
            shutil.copyfile(OUT/'import'/key/(key+'.step'),APP/'STEP 试件'/(title+'.step'))
    shutil.copyfile(OUT/'rocker-probes.json',APP/'逐件验收/摇臂局部复测.json')
    shutil.copyfile(OUT/'hotspots.json',APP/'逐件验收/方向异常区复测.json')
    shutil.copyfile(OUT/'resize.json',APP/'逐件验收/窗口与换刀复测.json')
    if TAG=='axis516':shutil.copyfile(OUT/'keyways.json',APP/'逐件验收/键槽翻面交接复测.json')
    shutil.copyfile(OUT/'index.html',APP/'十件试切报告.html')
    shutil.copyfile(OUT/'summary.json',APP/'验收汇总.json')
    shutil.copyfile(Path(__file__).with_name(TAG+'.txt'),APP/'使用说明.txt')

def replay_archive(archive,engine,result):
    prefix=APP.name+'/'
    cases={}
    with zipfile.ZipFile(archive) as z:
        for k in ('rocker','seat','step','plate','gear','yoke','rose','barrel','impeller','saddle'):
            a=Replay(engine)
            try:
                r=read(OUT/(k+'.json'))
                source=json.loads(z.read(prefix+'试切工程/'+r['source']['title']+'.axis'))
                j=a(op='load',**source)
                assert program_hash(j)==r['hash'], k
                mode='inspect_all' if k in ('rocker','seat','step','plate') else 'verify'
                v=a(op=mode)
                ref=r['report']
                assert not v['alarm'] and abs(v['time']-j['total'])<.001, k
                for field in ('solid','support','removed','normal'):
                    assert v[field]==ref[field], (k,field)
                if mode=='inspect_all':
                    # Timing varies between otherwise identical replays.
                    for item in (v,ref):
                        item['lateral'].pop('ms')
                    for field in ('adaptive','lateral','qualified','bores','rotary','transfer'):
                        assert v[field]==ref[field], (k,field)
                cases[k]=dict(check=mode,residual_mm3=v['solid']['residual_mm3'],
                              segments=j['segments'],alarm=v['alarm'])
                if mode=='inspect_all':cases[k]['qualified']=v['qualified']
                print(k,cases[k],flush=True)
            finally:
                a.close()
    json_save(result,cases)

def pack():
    record=summary()
    stage(record)
    archive=APP.parent/(APP.name+'.zip')
    base=APP.resolve()
    (ROOT/'build'/TAG).mkdir(parents=True,exist_ok=True)
    candidate=archive.with_suffix('.candidate.zip')
    with zipfile.ZipFile(candidate,'w',compression=zipfile.ZIP_DEFLATED,compresslevel=5) as z:
        for file in sorted(base.rglob('*')):
            if not file.is_file() or 'log' in file.relative_to(base).parts:continue
            z.write(file,arcname=file.relative_to(base.parent).as_posix())
    with zipfile.ZipFile(candidate) as z, tempfile.TemporaryDirectory(dir=ROOT/'build'/TAG) as temp:
        assert z.testzip() is None
        prefix=APP.name+'/'
        exe=prefix+'cnc.exe'
        assert exe in z.namelist()
        import hashlib
        for filename in ('cnc.exe','data/app.so','十件试切报告.html','验收汇总.json'):
            assert hashlib.sha256(z.read(prefix+filename)).hexdigest()==digest(APP/filename)
        assert digest(APP/'data/app.so')==digest(ROOT/'build/windows/x64/runner/Release/data/app.so')
        for q in record['cases']:
            member=prefix+'试切工程/'+q['title']+'.axis'
            assert hashlib.sha256(z.read(member)).hexdigest()==q['project']
        engine=Path(z.extract(prefix+'cnc_engine.dll',temp))
        assert digest(engine)==record['engine']
        # Let the worker process exit before cleaning up the staged native library.
        # Explicit dlclose can invalidate threads owned by the native runtime.
        receipt=Path(temp)/'replay.json'
        subprocess.run([sys.executable,'-B','-u',str(ENTRY),'--replay',
                        str(candidate),str(engine),str(receipt)],check=True)
        cases=read(receipt)
        assert set(cases)==set(KEYS)
        result=dict(engine=record['engine'],ui=digest(APP/'data/app.so'),zip=digest(candidate),files=len(z.infolist()),bytes=candidate.stat().st_size,
                    checked_projects=len(record['cases']),replayed_from_zip=cases,crc=True)
    candidate.replace(archive)
    json_save(OUT/'package-check.json',result)
    print(result)

if __name__=='__main__':
    if sys.argv[1:2]==['--replay']:
        replay_archive(*map(Path,sys.argv[2:]))
    else:
        pack()
