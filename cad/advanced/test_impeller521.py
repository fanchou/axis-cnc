"""Real end-to-end acceptance checks for a candidate blade route."""
import FreeCAD
import sys
from verify_axis520 import OUT, read, project, folder
def check(result,job):
    prior=read(OUT/'impeller.json')
    assert read(project('impeller'))['geometry']==job['geometry']
    assert dict(job['setup'],tools=prior['setup']['tools'])==prior['setup']
    assert len(job['setup']['tools'])<=8
    assert result['alarm'] is None and result['support']['bodies']==1 and not result['support']['loose']
    assert not result['solid']['deep'] and result['solid']['missing_mm3']<=prior['report']['solid']['missing_mm3']+1e-6
    assert result['solid']['residual_mm3']<.85*prior['report']['solid']['residual_mm3']
    assert result['normal']['high']<prior['report']['normal']['high']
    assert result['rotary']['joint_removed_mm3']>0
if __name__=='__main__':
    from verify_axis521 import OUT as NEW,project as selected
    record=read(NEW/'impeller.json')
    v=record['report']
    check(v,read(selected('impeller')))
    assert v['process']['flex_um']<50. and record['step']['high']<10
    before=read(OUT/'impeller.json')['report']
    assert v['refine']['solid']['missing_mm3']<=before['refine']['solid']['missing_mm3']+1e-6
    assert not v['refine']['alarm'] and not v['unavailable']
    for side in 'xy':
        assert v['lateral'][side]['deep']==0 and v['lateral'][side]['refined']['deep']==0
    assert not v['qualified']
    print('OK: full replay, actual removal, stock, deflection and STEP regressions')
