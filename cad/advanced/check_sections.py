"""Integrate every desktop section from the extracted AXIS 5.10 package.

The two vertical cuts are *different views of Z stock*. Neither replaces
the independent X/Y swept-volume replays in verify_axis510.py.
"""
from hashlib import sha256
from math import fsum
from time import perf_counter

from verify_axis510 import APP, OUT, ROOT, Replay, digest, json_save, read

PACKAGE=ROOT/'build/axis510/archive-check'/APP.name/'cnc_engine.dll'


def integrate(axis, job, reference, plane):
    dim = 0 if plane=='xz' else 1
    shape = (job['cols'],job['rows'])
    size, count = shape[dim],shape[1-dim]
    width = reference['step'][1-dim]
    heights = []
    t = perf_counter()
    for i in range(count):
        row=axis(op='section', plane=plane, index=i)
        assert row['plane']==plane and row['index']==i
        assert abs(row['position'] - (i+.5-count/2)*width)<1e-5
        assert len(row['columns'])==size and abs(row['pitch']-reference['step'][dim])<1.e-6
        totals = []
        for j in range(3):
            area = fsum(b-a for col in row['columns'] for a,b in col[j])*row['pitch']
            if j:
                emitted = row[['extra_mm2','missing_mm2'][j-1]]
                assert abs(area-emitted)<1e-4,(plane,i,j,area,emitted)
            totals.append(area)
        heights.append(totals)
    elapsed=perf_counter()-t
    volumes = dict(zip(('stock_mm3','residual_mm3','missing_mm3'),
                       (fsum(values)*width for values in zip(*heights))))
    error = {k:v-reference[k] for k,v in volumes.items()}
    # Summation here uses double precision on the exposed interval endpoints.
    # The engine's full-stock report forms each interval length in f32.
    assert max(map(abs,error.values()))<.01, (plane,error)
    return dict(slices=count,columns=count*size,seconds=elapsed,integrated=volumes,delta_mm3=error)


def run():
    report=read(OUT/'summary.json')
    assert digest(PACKAGE)==report['engine']
    checked=dict(engine=report['engine'],cases={})
    for key,c in report['cases'].items():
        axis=Replay(PACKAGE)
        try:
            job=axis(op='workpiece',key=key)
            assert sha256(job['code'].encode()).hexdigest()==c['code_hash']
            solid=axis(op='verify')['solid']
            solid.pop('map',None)
            assert solid==c['grids']['base']
            item={}
            for plane in ('xz','yz'):
                item[plane]=integrate(axis,job,solid,plane)
                print(key,plane,item[plane]['slices'],item[plane]['delta_mm3'],flush=True)
            checked['cases'][key]=item
        finally:
            axis.close()
    json_save(OUT/'sections-check.json',checked)


if __name__=='__main__':
    run()
