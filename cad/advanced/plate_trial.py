"""Build the AXIS-only example for the supplied cold plate revision.
No postprocessor, machine control or NC file export.
"""
import argparse
import json
from build import HERE, MODELS, DESIGNS, plate_bolts
from check_axis import Axis

P=MODELS/'plate'


def toolpath():
    # Programmed independently of the target surface. G54 at top centre.
    nc=['(蛇形流道冷板 v1 · 预制 R8 板坯 · 仅供 AXIS 离线仿真)',
        'G21 G17 G90 G94']
    def select(n,rpm,caption):
        if n>1:
            nc.extend(['G0 Z25','M9','M5'])
        nc.extend(['('+caption+')',f'T{n} M6',f'S{rpm} M3','M8'])

    def cycle(points,z):
        for i,(x,y) in enumerate(points):
            nc.append(f'G99 G83 X{x} Y{y} Z-{z} R2 Q3 F165' if i==0 else f'X{x} Y{y}')
        nc.extend(['G80','G0 Z5'])

    def counter(x,y,depths,r):
        nc.extend([f'G0 X{x} Y{y}','G0 Z2'])
        for d in depths:
            nc.extend([f'G1 Z-{d} F100',f'G1 X{x+r:g} F220',f'G3 I-{r} J0 F320',f'G1 X{x:g}'])
        nc.append('G0 Z5')

    ports=[(-56,-30),(-56,30)]
    select(1,4200,'T1 · Ø5.5 钻头 · 十二个安装孔')
    cycle(plate_bolts(),20.0)
    select(2,3700,'T2 · Ø7 钻头 · 进出口')
    cycle(ports,20.5)
    select(3,6700,'T3 · Ø8 中心切削平底刀 · 安装沉孔')
    for x,y in plate_bolts():
        counter(x,y,[2.5,5],.8)
    nc.append('(进出口集液沉腔)')
    for x,y in ports:
        counter(x,y,[2.5,5,7.5,10],1.6)
    nc.append('(三层蛇形槽 · 中心线回弯 R6)')
    for d in [3,6,9]:
        nc.extend(['G0 X-56 Y-30','G0 Z2',f'G1 Z-{d} F130'])
        for i in range(6):
            x=52 if i%2==0 else -52
            nc.append('G1 X-56 F480' if i==5 else f'G1 X{x} F480')
            if i<5:
                arc='G3' if i%2==0 else 'G2'
                nc.append(f'{arc} X{x} Y{-30+12*(i+1)} I0 J6 F350')
        nc.append('G0 Z5')
    select(4,10800,'T4 · Ø3 中心切削平底刀 · 密封圈槽')
    nc.extend(['G0 X-56.5 Y-39','G0 Z2'])
    for depth in [.9,1.8]:
        nc.extend([f'G1 Z-{depth} F55','G1 X56.5 F355','G3 X65.5 Y-30 I0 J9',
                   'G1 Y30','G3 X56.5 Y39 I-9 J0','G1 X-56.5','G3 X-65.5 Y30 I0 J-9',
                   'G1 Y-30','G3 X-56.5 Y-39 I9 J0'])
    nc.extend(['G0 Z25','M9','M5','M30'])
    return '\n'.join(nc)+'\n'


def create(axis,pitch):
    ref=DESIGNS['plate']
    if [ref[k] for k in ('length','width','base','lanes','pitch','slot_w','slot_depth','port_d','screw_d','seal_depth')] != [
            160,110,18,6,12,8,9,7,5.5,1.8]:
        raise ValueError('Adjust the v1 simulation plan after revising the cold plate dimensions.')
    setup=axis(op='example',id=16)['setup']
    drill,_,mill,_=setup['tools']
    setup.update(width=160,depth=110,height=18,pitch=pitch,parallels=True,precise_arcs=True,
                 tools=[dict(drill,id=1,diameter=5.5),dict(drill,id=2,diameter=7.),
                        dict(mill,id=3),dict(mill,id=4,diameter=3.,length=30.,flute=10.,teeth=2)])
    code=toolpath()
    raw=axis(op='blank',setup=setup,path=str(P/'preform.stl'),code='G0 Z10\nM30')
    assert raw['custom']
    trial=axis(op='reference',setup=setup,path=str(P/'plate.stl'),code=code,retain=True)
    assert trial['custom'] and trial['model']
    project=dict(setup=trial['setup'],code=trial['code'],geometry=axis(op='geometry'))
    assert all(project['geometry'][prop] for prop in ('blank','surface','stl'))
    encoded=json.dumps(project,ensure_ascii=False,separators=(',',':'))
    replay=axis(op='load', **json.loads(encoded))
    assert replay['ended'] and replay['custom'] and replay['model']
    r=axis(op='verify')
    print(f"{pitch} mm, {trial['segments']} segments",r['alarm'],r['deviation'],r['profile'],flush=True)
    if r['alarm'] or not r['profile']:
        raise RuntimeError('AXIS verification failed')
    report={k:r[k] for k in ('alarm','time','removed','deviation','profile','support','over_at','left_at')}
    report.update(pitch_mm=pitch,segments=trial['segments'],simulated_seconds=trial['total'])
    print('removed',r['removed'],'peaks',r['over_at'],r['left_at'],flush=True)
    # Negative control: only reduce the seal cutter by 0.5 mm. This in-memory
    # comparison must detect material left on the groove shoulders.
    wrong=json.loads(encoded)
    wrong['setup']['tools'][3]['diameter']=2.5
    axis(op='load',**wrong)
    fail=axis(op='verify')
    assert not fail['alarm'] and fail['profile']['high']>r['profile']['high']
    print('T4 diameter 2.5:',fail['profile']['high'],'high samples, peak mm',fail['deviation'][1])
    report['negative_control']=dict(tool='T4',diameter_mm=2.5,high=fail['profile']['high'],
                                    deviation=fail['deviation'],example=fail['left_at'])
    assert report['profile']['deep']==0 and report['profile']['high']==0
    assert report['support']['loose']==0 and report['support']['unsupported']==0
    # The bundled part uses the same program with independent preform and target meshes.
    plan=dict(setup=project['setup'],code=code)
    (P/'plate-plan.json').write_text(json.dumps(plan,ensure_ascii=False,indent=2)+'\n',encoding='utf8')
    (P/'plate-trial.axis').write_text(encoded,encoding='utf8')
    (P/'trial-check.json').write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n',encoding='utf8')


def main():
    ap=argparse.ArgumentParser()
    ap.add_argument('--dll',default=HERE.parents[1]/'build/windows/x64/runner/Release/cnc_engine.dll')
    ap.add_argument('--pitch',type=float,default=.125)
    args=ap.parse_args()
    engine=Axis(args.dll)
    try:
        create(engine,args.pitch)
    finally:
        engine.close()


if __name__=='__main__':
    main()

