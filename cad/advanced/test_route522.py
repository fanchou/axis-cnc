"""Check order independence, collision rollback and feed capping on real rest stock."""
import FreeCAD
from hub522 import D,read,candidates
from verify_axis522 import Replay,DLL,OUT,json_save,digest

def test():
    a=Replay(DLL)
    try:
        j=read(D/'base.axis')
        f=read(D/'fine.axis')['geometry']['blank']
        assert a(op='load',**j)['custom']
        # One sector is sufficient for deterministic tool ranking. Check that
        # losing attempts, including an explicit plunge into the hub, have
        # no effect on the winning program or on the original blank.
        opts=list(candidates(a,j['setup'],1,.27,'hub'))
        def select(items):
            return a(op='route_plan',fine_blank=f,options=items,feed=240,min_mm3=.003)
        clean=select(opts)
        reversed_trial=select(opts[::-1])
        bad=dict(tool=4,paths=[[[12.,1.,-23.,0.,0.],[13.,1.,-23.,0.,0.]]])
        blocked=select([bad])
        assert blocked['selected'] is None and not blocked['code']
        assert blocked['options'][0]['tally']['blocked']==1
        trial=select([bad,opts[1]])
        assert clean['selected']==reversed_trial['selected']==trial['selected']==8
        assert clean['code']==reversed_trial['code']==trial['code']
        assert a(op='rest_blank')['blank']==j['geometry']['blank']
        winner=next(o for o in clean['options'] if o['tool']==clean['selected'])
        assert max(winner['flex_um'])<=48. and winner['adjustments']>0
        assert winner['tally']['reversed']>0 and winner['tally']['fine_interlock']>0
        for option in [dict(tool=99,paths=[]),dict(tool=6,paths=[]),dict(tool=8,paths=[[]])]:
            try:select([option])
            except ValueError:pass
            else:raise AssertionError(option)
        a(op='load',**dict(j,code=clean['code']))
        moved=a(op='verify')
        assert not moved['alarm'] and abs(moved['removed']-winner['removed'][0])<.00001
        guard=a(op='sweep_guard',from_line=1,margin_mm=.002)
        assert guard==winner['sweep']
        assert 'stages' not in (moved['routing'] or {})
        a(op='load',**dict(j,code='T8 M6\nM3 S10500\nG1 X12 Y1 Z-23 F100\nM30\n'))
        danger=a(op='sweep_guard',from_line=1,margin_mm=.002)
        assert not danger['passed'] and danger['first'][0]==3
        summary=dict(engine=digest(DLL),order_independent=True,stock_unchanged=True,
            selected=clean['selected'],options=clean['options'],blocked=danger)
        json_save(OUT/'selector-check.json',summary)
        print('OK',winner['removed'],danger)
    finally:a.close()
if __name__=='__main__':test()
