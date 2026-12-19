"""Build the standalone comparison page only from matching replay records."""
import base64
import hashlib
import json
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
OUT = ROOT / 'reports/precision'
PARTS = {
    'yoke': ('双耳回转支座', '双侧 90° 分度，铣出轴承孔、端盖沉孔和耳顶圆弧。加强肋与肩部仍需清理。'),
    'barrel': ('闭槽圆柱凸轮', 'A 轴转至 90°，C 轴连续回转。分圈径向切入三周期闭槽，再修槽底和两侧。'),
    'impeller': ('分流式扭叶叶轮', '用 Ø3.5 刀精修轮廓，再以 28° 倾斜分度清理九组叶道。扭叶背侧仍是残料最集中的地方。'),
    'gear': ('腹板式渐开线齿轮', '双面开粗后用 Ø2 刀清理齿形和扇窗。齿根、斜面及窄角仍有余量。'),
    'rocker': ('三支点轻量化摇臂', '翻面保留前序材料，用 Ø4 刀补铣加强筋、减重腔和阶梯轴孔。'),
    'plate': ('蛇形流道冷板', '从带圆角的预制坯开始，四刀钻铣。修正槽肩离散和圆弧插补。预制坯边界、钻尖等未判定点需复核。'),
    'rose': ('初绽 · 黄铜玫瑰', '保留整块黄铜双面加工方案。先加工花托和外轮廓，翻面后交叉精铣花心。作为自由曲面回归件。'),
}


def sha(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest() if hasattr(hashlib, 'file_digest') else hashlib.sha256(stream.read()).hexdigest()


def read(name):
    return json.loads((OUT / name).read_bytes())


def image(name):
    return 'data:image/png;base64,' + base64.b64encode((OUT / name).read_bytes()).decode('ascii')


def slim(run):
    assert run['alarm'] is None and run['support']['bodies'] == 1
    assert run['support']['loose'] == 0 and run['support']['unsupported'] == 0
    return {k: v for k, v in run['solid'].items() if k != 'map'}


def collect():
    before, after = [sha(ROOT / 'build' / ('AXIS-CNC-v' + version) / 'cnc_engine.dll')
                     for version in ('5.6.0', '5.7.0')]
    cases = {}
    for key, (title, note) in PARTS.items():
        old, new = [read(tag + '/' + key + '.json') for tag in ('before', 'after')]
        assert old['key'] == new['key'] == key and old['sha'] == before and new['sha'] == after
        assert old['setup']['tolerance'] == new['setup']['tolerance']
        cad = new['cad_samples']
        for ext, field in [('step', 'step'), ('stl', 'mesh')]:
            assert sha(HERE / 'models' / key / (key + '.' + ext)) == cad[field]
        exported = new['export']
        assert sha(OUT / 'after' / (key + '.stl')) == exported['sha256']
        assert abs(exported['delta']) < .001
        initial, base, fine = slim(old['base']), slim(new['base']), slim(new['fine'])
        assert initial['step'] == base['step'] and not base['deep'] and not fine['deep']
        assert not cad['short'] and not new['base']['normal']['deep']
        cases[key] = dict(name=title, note=note, prior=initial, base=base, fine=fine,
                          tolerance=new['setup']['tolerance'], normal=new['base']['normal'],
                          step={k: v for k, v in cad.items() if k != 'values'},
                          export=exported, segments=new['segments'], seconds=new['seconds'],
                          code_hash=new['code_hash'], program_s=new['base']['time'])
    group = [c for k, c in cases.items() if k not in ('plate', 'rose')]
    a, b = [sum(c[k]['residual_mm3'] for c in group) for k in ('prior', 'base')]
    slots, rail = read('slots/validation.json'), read('rail/validation.json')
    assert slots['engine'] == rail['engine_sha256'] == after
    checks = {}
    for label, trial in slots['cases'].items():
        checks[label] = [trial[k]['residual_mm3'] for k in ('base', 'fine')]
    for label in ('both', 'no_back'):
        checks[label] = [rail[label][k]['residual_mm3'] for k in ('solid', 'fine')]
    return dict(before=before, after=after, prior_mm3=a, current_mm3=b,
                reduction_pct=100*(1-b/a), both_pass=sum(c['base']['passed'] and c['fine']['passed']
                                                       for c in cases.values()),
                controls=checks, cases=cases)


def main():
    data = collect()
    print({k: v for k, v in data.items() if k != 'cases'})
    (OUT / 'summary.json').write_text(json.dumps(data, ensure_ascii=False, indent=2, allow_nan=False), encoding='utf-8')
    for key, case in data['cases'].items():
        case['images'] = [image(path + '.png') for path in
                          ['before/'+key, 'after/'+key, 'after/'+key+'-cad', 'after/'+key+'-raw']]
    data['trials'] = {k: image(k+'.png') for k in ['slots/rough', 'slots/finish', 'rail/no_back-bottom', 'rail/both-bottom']}
    template = (HERE / 'precision.html').read_text(encoding='utf-8')
    report = template.replace('/*DATA*/', json.dumps(data, ensure_ascii=False, allow_nan=False))
    (OUT / 'index.html').write_text(report, encoding='utf-8')


if __name__ == '__main__':
    main()
