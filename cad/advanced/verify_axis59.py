"""Check the 5.9 shipping build against physical removal from the same 5.8 jobs."""
from pathlib import Path
import json
import sys
from verify_precision import ROOT, PARTS, Replay, digest, summary, json_save

OUT=ROOT/'reports/axis59'
BASE=ROOT/'reports/axis58/after'
DLL=ROOT/'build/AXIS-CNC-v5.9.0/cnc_engine.dll'

def run(keys):
    a=Replay(DLL)
    try:
        for key in keys:
            old=json.loads((BASE/(key+'.json')).read_bytes())
            result=summary(a,key,DLL,'after',output=OUT,comparison=BASE)
            side=a(op='lateral')
            result['lateral']=side
            result['unchanged']={
                'source':result['code_hash']==old['code_hash'],
                'normal':result['cad_samples']==old['cad_samples'],
                'stl':result['export']['sha256']==old['export']['sha256'],
                **{k:result[k]['solid']==old[k]['solid'] for k in ('base','fine')},
                **{k:side[k]==old['lateral'][k] for k in 'xy'},
            }
            print('compared',key,result['unchanged'],flush=True)
            json_save(OUT/'after'/(key+'.json'),result)
    finally:
        a.close()

if __name__=='__main__':
    run(sys.argv[1:] or PARTS)
