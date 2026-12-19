"""Full ZIP-candidate regression with two Z grids and two lateral grids."""
from verify_precision import summary, PARTS, OUT, ROOT, Replay, MODELS, json_save, digest
from pathlib import Path
import base64,json,hashlib,sys

DEST=ROOT/'reports/axis58'
def check(a,dll,key):
    old=json.loads((OUT/'after'/(key+'.json')).read_bytes())
    assert old['sha']==digest(ROOT/'build/AXIS-CNC-v5.7.0/cnc_engine.dll')
    current=summary(a,key,dll,'after',output=DEST,comparison=OUT/'after')
    assert hashlib.sha256(base64.b64decode(a(op='geometry')['stl'])).hexdigest()==current['cad_samples']['mesh']
    assert current['cad_samples']['short']==current['base']['normal']['deep']==0
    assert abs(current['export']['delta'])<.001
    if key=='impeller':
        assert current['base']['solid']['coverage_pct']>98.7
        assert current['fine']['solid']['coverage_pct']>98.7
        assert current['base']['solid']['access']['enclosed_mm3']<3700
    else:
        assert old['code_hash']==current['code_hash']
    side=a(op='lateral')
    print(key,'sides',round(side['ms']/1000,3),[(k,round(side[k]['residual_mm3'],3),side[k]['high'],side[k]['deep']) for k in 'xy'],flush=True)
    for k in 'xy':
        assert side[k]['available']
        if key!='rose':assert side[k]['deep']==0
    assert side['passed']==(key=='plate')
    current['lateral']=side
    # Independently replaying the sides must not alter the original Z result.
    assert a(op='verify')['solid']==current['base']['solid']
    json_save(DEST/'after'/(key+'.json'),current)
if __name__=='__main__':
    dll=Path(sys.argv[1]).resolve()
    a=Replay(dll)
    try:
        for k in sys.argv[2:] or PARTS:check(a,dll,k)
    finally:a.close()
