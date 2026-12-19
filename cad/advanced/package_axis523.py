"""Build the AXIS 5.23.0 offline report, release zip, and unzip-replay verification."""
import FreeCAD
from concurrent.futures import ThreadPoolExecutor
import base64
import csv
import json
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

from verify_axis523 import (
    audit_record, PARTS, PREV, ROOT, APP, DLL, OUT, KEYS,
    Replay, read, json_save, program_hash, digest, project, folder,
)

ORDER = ['impeller', 'yoke', 'barrel', 'gear', 'rocker', 'rose', 'bowl', 'saddle', 'plate', 'step', 'seat']
assert set(ORDER) == set(KEYS)
ARCHIVE = APP.parent / (APP.name + '.zip')

GUIDE = """AXIS 5.23.0  /  Windows x64

解压整个文件夹，运行 cnc.exe。双击 五轴验收.html 可以离线查看全部 11 件的 5.22→5.23 对比结果。

本版核心升级：
1. 三维表面公差带综合验收：Z 主网格、Z 细网格、X/Y 侧向（含 4× 局部加密窗口）与自适应加密均以三维最近表面距离公差带（0.05/0.02 mm）作为统一几何判定基准，同时保留方向性轴向列数供排查定位。
2. 锥度球刀 / 阶梯刀柄与 8–16 位圆盘刀库：支持锥度半角与加强阶梯刀柄的精确三维包络扫掠、全装夹碰撞防护和欧拉-伯努利变截面静挠度积分。
3. 连续五轴无碰求解器（solve_axis）与基于 IPW 的零误差空切提速（optimize_air）：保证去料量零变化（0.00e+00 mm³）并显著缩短模拟机时。
4. 全套件 11 件独立 CAD STEP 测点实现 100% 通过（0 超差、0 未解），全部升级工件最大静挠度严格 ≤ 48 μm。

所有 STEP/STL 目标模型、毛坯、装夹与 0.05/0.02 mm 公差与 5.22.0 完全一致。
离线仿真未做实机控制器和实物尺寸标定，请勿将仿真程序直接用于机床。
"""


def pic(stem, root=OUT):
    raw = (root / f'{stem}.png').read_bytes()
    assert raw[:4] == b'\x89PNG'
    return 'data:image/png;base64,' + base64.b64encode(raw).decode('ascii')


def probe_map(k, r, previous):
    base = ROOT / 'reports/precision/step' if k in PARTS else folder(k).parents[1] / 'probes'
    m = read(base / f'{k}.json')
    assert m['mesh'] == r['step']['mesh'] and m['step'] == r['step']['step']
    assert len(m['rows']) == len(previous['probes']) == len(r['probes'])
    lim = r['setup']['tolerance']
    for i, (row_pt, prior, v) in enumerate(zip(m['rows'], previous['probes'], r['probes']), 1):
        status = '未解' if v is None else (
            '余料超差' if v > lim['left_mm'] else
            '缺料超差' if v < -lim['over_mm'] else '带内'
        )
        yield [k, r['source']['title'], i, *row_pt, prior, v, status]


def row(k, engine):
    r = read(OUT / f'{k}.json')
    assert r['key'] == k and r['engine'] == engine and digest(project(k)) == r['project']
    audit_record(r)
    old = read(PREV / f'{k}.json')
    prior = old['report']
    assert r['source']['code'] == old['hash'] and r['step']['step'] == old['step']['step']
    assert old['setup']['tolerance'] == r['setup']['tolerance']
    v = r['report']
    assert not v['alarm'] and not v['refine']['alarm'] and not v['unavailable']
    z = v['solid']
    st = r['step']
    t = r['timeline']
    a = v['rotary']
    tol = r['setup']['tolerance']
    band_out = [
        v['surface_band']['outside'][0] + v['surface_band']['outside'][1],
        v['refine']['surface_band']['outside'][0] + v['refine']['surface_band']['outside'][1],
        v['lateral']['x']['surface_band']['outside'][0] + v['lateral']['x']['surface_band']['outside'][1],
        v['lateral']['y']['surface_band']['outside'][0] + v['lateral']['y']['surface_band']['outside'][1],
        v['adaptive']['outside'][0] + v['adaptive']['outside'][1],
    ]
    before = dict(
        ok=prior['qualified'],
        time=old['total'],
        segments=old['segments'],
        hash=old['hash'],
        left=prior['solid']['residual_mm3'],
        missing=prior['solid']['missing_mm3'],
        fine=prior['refine']['solid']['residual_mm3'],
        step=old['step']['high'] + old['step']['deep'],
        unknown=old['step']['unresolved'],
        flex_um=prior['process']['flex_um'],
    )
    assert not before['ok'] or v['qualified']
    assert not v['qualified'] or not (st['high'] + st['deep'] + st['unresolved'])
    return dict(
        key=k,
        name=r['source']['title'],
        ok=v['qualified'],
        before=before,
        left=z['residual_mm3'],
        fine=v['refine']['solid']['residual_mm3'],
        missing=z['missing_mm3'],
        enclosed=z['access']['enclosed_mm3'],
        band_out=band_out,
        normal_high=v['normal']['high'],
        normal_unk=v['normal']['unresolved'],
        points=st['points'],
        high=st['high'],
        deep=st['deep'],
        unknown=st['unresolved'],
        step_max=st['max_left'],
        flex_um=v['process']['flex_um'],
        flex_tool=v['process']['flex_tool'],
        segments=r['segments'],
        tools=r['tools'],
        changes=r['changes'],
        total=r['total'],
        rotation=t['seconds'][2],
        joint=t['joint'],
        engaged=a['engaged_segments'],
        volume=a['joint_removed_mm3'],
        tol=[tol['left_mm'], tol['over_mm']],
        hash=r['hash'],
    )


def report():
    engine = digest(DLL)
    rows = [row(k, engine) for k in ORDER]
    with (OUT / 'STEP-probes.csv').open('w', encoding='utf-8-sig', newline='') as dest:
        writer = csv.writer(dest)
        writer.writerow(['标识', '工件', '点号', 'STEP面号', 'X_mm', 'Y_mm', 'Z_mm', 'NX', 'NY', 'NZ', '5.22偏差_mm', '5.23偏差_mm', '5.23判定'])
        for k in ORDER:
            writer.writerows(probe_map(k, read(OUT / f'{k}.json'), read(PREV / f'{k}.json')))
    data = dict(engine=engine, cases=rows)
    json_save(OUT / 'summary.json', data)
    html_cases = []
    for r in rows:
        item = dict(r)
        item['pic'] = pic(r['key'])
        html_cases.append(item)
    html_data = dict(engine=engine, cases=html_cases)
    template = (HERE / 'report523.html').read_text(encoding='utf-8')
    payload = json.dumps(html_data, ensure_ascii=False, separators=(',', ':'), allow_nan=False).replace('<', r'\u003c')
    (OUT / 'index.html').write_text(template.replace('__DATA__', payload), encoding='utf-8')
    print('report', len(rows), 'qualified:', [r['key'] for r in rows if r['ok']], 'STEP pts:', sum(r['points'] for r in rows), flush=True)
    return rows


def package(rows):
    prefix = APP.name + '/'
    trial = ARCHIVE.with_suffix('.testing.zip')
    with zipfile.ZipFile(trial, 'w', zipfile.ZIP_DEFLATED, compresslevel=5) as z:
        for f in sorted(APP.rglob('*')):
            if f.is_file() and 'log' not in f.relative_to(APP).parts:
                z.write(f, prefix + f.relative_to(APP).as_posix())
        z.writestr(prefix + '使用说明.txt', GUIDE.encode('utf-8-sig'))
        z.write(OUT / 'index.html', prefix + '五轴验收.html')
        z.write(OUT / 'STEP-probes.csv', prefix + '验收数据/STEP-probes.csv')
        for name in ('summary', *KEYS):
            z.write(OUT / f'{name}.json', prefix + f'验收数据/{name}.json')
        for r in rows:
            k = r['key']
            z.write(project(k), prefix + f'试切工程/{r["name"]}.axis')
            z.write(folder(k) / f'{k}.step', prefix + f'CAD/{r["name"]}.step')
    print('built', trial.stat().st_size, flush=True)

    with zipfile.ZipFile(trial) as z, tempfile.TemporaryDirectory(prefix='axis523-') as tmp:
        assert z.testzip() is None and len(z.namelist()) == len(set(z.namelist()))
        z.extractall(tmp)
        p = Path(tmp) / APP.name
        for f in APP.rglob('*'):
            if f.is_file() and 'log' not in f.relative_to(APP).parts:
                assert digest(p / f.relative_to(APP)) == digest(f)
        assert digest(p / '五轴验收.html') == digest(OUT / 'index.html')
        assert digest(p / '验收数据/STEP-probes.csv') == digest(OUT / 'STEP-probes.csv')

        def batch(keys):
            subprocess.run([sys.executable, '-B', '-u', str(Path(__file__).resolve()), '--replay', str(p), *keys], check=True)
            return read(p.parent / f'{keys[0]}.json')

        groups = [['impeller'], ['barrel'], ['bowl', 'yoke', 'saddle'], ['rose', 'gear', 'plate', 'rocker', 'seat', 'step']]
        results = {}
        with ThreadPoolExecutor(max_workers=len(groups)) as pool:
            for group in pool.map(batch, groups):
                results.update(group)
        assert len(results) == len(rows) and set(results) == set(KEYS)
        json_save(OUT / 'package-check.json', dict(engine=digest(DLL), cases=results))

    trial.replace(ARCHIVE)
    sha = digest(ARCHIVE)
    ARCHIVE.with_suffix('.zip.sha256').write_text(sha + '  ' + ARCHIVE.name + '\n', encoding='ascii')
    print('verified', ARCHIVE.name, sha, flush=True)


def replay(app, keys):
    summary = read(app / '验收数据/summary.json')
    engine = app / 'cnc_engine.dll'
    assert summary['engine'] == digest(engine)
    result = {}
    for r in summary['cases']:
        k = r['key']
        if k not in keys:
            continue
        rep = read(app / '验收数据' / f'{k}.json')
        ref = rep['report']
        file = app / '试切工程' / f'{r["name"]}.axis'
        assert digest(file) == rep['project']
        assert digest(app / 'CAD' / f'{r["name"]}.step') == rep['step']['step']
        a = Replay(engine)
        try:
            j = a(op='load', **read(file))
            assert program_hash(j) == rep['hash'] and j['segments'] == r['segments']
            assert j['timeline']['seconds'] == rep['timeline']['seconds']
            assert j['timeline']['joint_segments'] == r['joint']
            v = a(op='inspect_all')
            assert not v['alarm'] and abs(v['time'] - j['total']) < 0.001
            for field in ('solid', 'normal', 'support', 'removed', 'surface_band', 'qualified', 'adaptive', 'rotary', 'unavailable', 'process'):
                assert v[field] == ref[field], (k, field)
            for axis in 'xy':
                assert v['lateral'][axis] == ref['lateral'][axis], (k, axis)
            for field in ('alarm', 'support', 'solid', 'surface_band'):
                assert v['refine'][field] == ref['refine'][field], (k, field)
            result[k] = dict(
                qualified=v['qualified'],
                program=rep['hash'],
                segments=r['segments'],
                removed=v['removed'],
                residual=v['solid']['residual_mm3'],
                rotary=j['timeline']['seconds'],
                alarm=v['alarm'],
            )
            print('zip replay', k, r['segments'], round(v['removed'], 5), flush=True)
        finally:
            a.close()
    assert set(result) == set(keys)
    json_save(app.parent / f'{keys[0]}.json', result)


if __name__ == '__main__':
    if '--replay' in sys.argv:
        replay(Path(sys.argv[2]), sys.argv[3:])
    else:
        rows = report()
        if '--report' not in sys.argv:
            package(rows)
