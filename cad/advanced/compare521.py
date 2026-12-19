"""Compare feed-limited versions of successful simulations under one tool limit."""
import FreeCAD
from impeller521 import PREVIOUS,ROOT,WORK,read,json_save
from verify_axis521 import OUT
def main():
    selected=read(OUT/'feed.json')['label']
    trial=[]
    for key,name in [('best18','Ø1.8 · 叶根和局部轮毂'),('best16','Ø1.6 · 叶根和局部轮毂'),
                     ('fast16','Ø1.6 · 仅叶根'),('angle16','Ø1.6 · 叶根和内侧 18°'),
                     ('inner16','Ø1.6 · 叶根和内侧 15°'),('both16','Ø1.6 · 叶根、内侧和局部轮毂')]:
        test=read(WORK/f'{key}.json')
        timing=read(WORK/f'{key}-feed.json')
        v=test['report']
        assert not v['alarm'] and v['support']['bodies']==1 and not v['support']['loose']
        assert timing['after_um']<48. and v['solid']['deep']==0 and not test['deep']
        trial.append(dict(id=key,label=name+(' · 采用' if key==selected else ''),left=v['solid']['residual_mm3'],
            minutes=timing['new_seconds']/60.,high=test['high'],unresolved=test['unknown'],
            missing=v['solid']['missing_mm3'],normal=v['normal']['high'],segments=test['segments'],
            hash_before_feed=test['hash'],flex=timing['after_um']))
    assert selected=='inner16' and trial[4]['minutes']<trial[3]['minutes']
    assert trial[4]['high']==trial[5]['high'] and trial[4]['unresolved']==trial[5]['unresolved']
    t=trial[5]['minutes']-trial[4]['minutes']
    d=trial[4]['left']-trial[5]['left']
    desc=f'与额外精修轮毂的组合相比，采用的方案节约 {t:.1f} 分钟，余料多 {d:.2f} mm³。两者的 STEP 余料超差点和未解点数相同。另有深入轮毂的试算触发底部支撑联锁，已排除。'
    json_save(OUT/'candidates.json',dict(rows=trial,decision=desc))
    print(desc)
if __name__=='__main__':main()
