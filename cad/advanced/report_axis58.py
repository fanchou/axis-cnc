"""Verify all source fingerprints before generating the offline AXIS 5.8 report."""
import base64,json
from pathlib import Path
from report_precision import HERE,ROOT,PARTS,sha

DEST = ROOT/'reports/axis58'
APP = ROOT/'build/AXIS-CNC-v5.8.0'
OLD = ROOT/'reports/precision/after'

def read(path):
    return json.loads(path.read_bytes())

def slim(v):
    return {k:t for k,t in v.items() if k not in ('map','values')}

def image(path):
    return 'data:image/png;base64,' + base64.b64encode(path.read_bytes()).decode('ascii')

def build():
    engine=sha(APP/'cnc_engine.dll')
    baseline=sha(ROOT/'build/AXIS-CNC-v5.7.0/cnc_engine.dll')
    die=read(DEST/'die/validation.json')
    slots=read(DEST/'slots/validation.json')
    rail=read(DEST/'rail/validation.json')
    assert engine==die['engine']==slots['engine']==rail['engine_sha256']
    assert die['step']==sha(DEST/'die/die.step')
    cases={}
    pics={}
    for key in ('impeller','rose','plate','yoke','barrel','gear','rocker'):
        before=read(OLD/(key+'.json'))
        after=read(DEST/'after'/(key+'.json'))
        assert before['sha']==baseline and after['sha']==engine
        for field,ext in [('mesh','stl'),('step','step')]:
            assert before['cad_samples'][field]==after['cad_samples'][field]==sha(HERE/'models'/key/(key+'.'+ext))
        assert after['export']['sha256']==sha(DEST/'after'/(key+'.stl'))
        assert after['base']['alarm'] is None and after['fine']['alarm'] is None
        assert after['setup']['tolerance']==before['setup']['tolerance']
        a,b=before['cad_samples']['values'],after['cad_samples']['values']
        assert len(a)==len(b)
        matched=[(x,y) for x,y in zip(a,b) if x is not None and y is not None]
        name,note=PARTS[key]
        if key=='impeller':note='保留分度粗清，追加 144 条 Ø2.7 球刀精修路径。刀轴沿 STEP 扭叶连续改变，叶根与轮毂之间仍有遮挡。'
        if key=='rose':note='Z 向两档均达标。侧向复算检测到余量与缺料超差，需结合曲面法向和局部截面复核。'
        z=after['base']['solid']
        side=after['lateral']
        views={'z':z,'x':side['x'],'y':side['y']}
        cases[key]=dict(name=name,note=note,prior=slim(before['base']['solid']),
            fine=slim(after['fine']['solid']),step=slim(after['cad_samples']),
            tolerance=after['setup']['tolerance'],
            normal=after['base']['normal'],export=after['export'],segments=after['segments'],
            code_hash=after['code_hash'],ms=side['ms'],time=after['base']['time'],
            common=len(matched),excess_growth=sum(y-x>.0001 for x,y in matched),
            matched_growth=sum(abs(y)-abs(x)>.0001 for x,y in matched),
            **{k:slim(t) for k,t in views.items()})
        pics[key]=dict(maps={k:t['map'] for k,t in views.items()},
            images=[image(OLD/(key+'.png'))]+[image(DEST/'after'/(key+suffix+'.png')) for suffix in ('','-cad','-raw')])
    local=read(DEST/'rose-sides.json')
    rose=cases['rose']
    assert (local['engine'],local['step'],local['code_hash'])==(engine,rose['step']['step'],rose['code_hash'])
    for k in 'xy':
        probe=local[k]
        summary=probe['summary']
        assert len({r['tile'] for r in probe['rays'] if r['count']})==summary['tiles']
        assert summary['axial_deep']==rose[k]['deep'] and summary['odd_intersections']==0
        assert len(probe['probes'])==summary['measured']+summary['unresolved']
    rose['local']={k:local[k]['summary'] for k in 'xy'}
    data=dict(engine=engine,baseline=baseline,cases=cases,die=die)
    (DEST/'summary.json').write_text(json.dumps(data,ensure_ascii=False,indent=2,allow_nan=False),encoding='utf8')
    for key in cases:cases[key].update(pics[key])
    data['die_pics']=[image(DEST/'die'/(key+'.png')) for key in ('rough','ball')]
    styles=(HERE/'precision.html').read_text('utf8').split('<style>')[1].split('</style>')[0]
    html=(HERE/'orthogonal.html').read_text('utf8').replace('/*CSS*/',styles)
    html=html.replace('/*DATA*/',json.dumps(data,ensure_ascii=False,allow_nan=False))
    (DEST/'index.html').write_text(html,encoding='utf8')
    for k,v in cases.items():
        print(k,v['segments'],round(v['z']['residual_mm3'],3),v['common'],v['matched_growth'],v['step']['unresolved'])

if __name__=='__main__':build()
