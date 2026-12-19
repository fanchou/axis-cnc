"""Reproduce the stock, contact and ATC checks for the 5.10 Windows package."""
import json
import sys

from verify_precision import ROOT, Replay, PARTS, summary, digest, json_save
from check_tool_changes import inspect

OUT=ROOT/'reports/axis510'
APP=ROOT/'build/AXIS-CNC-v5.10.0'
DLL=APP/'cnc_engine.dll'
BASE=ROOT/'reports/axis59/after'
REVISED={'impeller','barrel','gear'}


def read(p):
    return json.loads(p.read_bytes())


def compare(key):
    axis=Replay(DLL)
    try:
        old=read(BASE/(key+'.json'))
        result=summary(axis,key,DLL,'after',output=OUT,comparison=BASE)
        side=axis(op='lateral')
        result['lateral']=side
        out=OUT/'after'/(key+'.json')
        json_save(out,result)
        for axis_name in ('base','fine','x','y'):
            path=[axis_name,'solid'] if axis_name in ('base','fine') else ['lateral',axis_name]
            a,b=(q[path[0]][path[1]] for q in (old,result))
            assert a['step']==b['step'] and a['deep']>=b['deep']
            if key in REVISED:
                assert b['residual_mm3']<.65*a['residual_mm3'], (key,b['residual_mm3'])
            else:
                assert a==b
                assert old['export']['sha256']==result['export']['sha256']
                assert old['code_hash']==result['code_hash']
        assert not result['cad_samples']['short']
        if key in REVISED:
            assert result['cad_samples']['excess']<old['cad_samples']['excess']
        if key=='plate':
            assert result['cad_samples']['unresolved']==0
        print('sides and contacts',key,result['cad_samples']['excess'],result['cad_samples']['unresolved'],flush=True)
        s=result['base']['solid']
        point=s['access']['hidden_at'] or s['left_at'] or [0.,0.]
        for plane,k in [('xz',1),('yz',0)]:
            count=round(result['setup'][['width','depth'][k]]/s['step'][k])
            i=int(point[k]/s['step'][k]+count*.5)
            row=axis(op='section',plane=plane,index=i)
            assert row['plane']==plane and row['index']==i
            for name,t in [('extra_mm2',1),('missing_mm2',2)]:
                area=sum(b-a for strips in row['columns'] for a,b in strips[t])*row['pitch']
                assert abs(area-row[name])<.0001
            json_save(OUT/'after'/(key+'-'+plane+'.json'),row)
        job=axis(op='workpiece',key=key)
        changes=inspect(axis,job)
        end=axis(op='verify')
        assert not end['alarm'] and abs(end['removed']-result['base']['removed'])<.0001
        assert end['solid']==result['base']['solid']
        result['cycles']=changes
        result['magazine']=job['magazine']
        json_save(out,result)
        print('completed',key,len(changes),flush=True)
    finally:
        axis.close()


if __name__=='__main__':
    for name in sys.argv[1:] or PARTS:
        compare(name)
