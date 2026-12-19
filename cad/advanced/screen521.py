"""Full replay before promoting a candidate to the workpiece library."""
from impeller521 import *
from test_impeller521 import check
def screen(name):
    a=Replay(ENGINE)
    try:
        j=read(WORK/(name+'-feed.axis'))
        b=a(op='load',**j)
        assert a(op='geometry')==j['geometry'] and b['code']==j['code']
        v=a(op='inspect_all')
        info=read(WORK/(name+'.json'))
        expected=read(WORK/(name+'-feed.json'))
        print(name,v['alarm'],v['refine'].get('alarm'),v['unavailable'],flush=True)
        result=dict(hash=program_hash(b),segments=b['segments'],total=b['total'],report=v)
        json_save(WORK/(name+'-screen.json'),result)
        assert not v['alarm'] and not v['refine']['alarm'] and not v['unavailable']
        check(v,j)
        assert v['solid']==info['report']['solid']
        assert abs(v['process']['flex_um']-expected['after_um'])<1e-6
        for q in (v['solid'],v['refine']['solid'],v['adaptive'],v['lateral']['x'],v['lateral']['y']):
            print(name,q['high'],q['deep'],q['residual_mm3'],q['missing_mm3'],flush=True)
            assert not q['deep']
    finally:a.close()
if __name__=='__main__':screen(sys.argv[1])
