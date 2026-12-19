"""Check actual reference import through the local AXIS FFI, without machine output."""
import argparse
from ctypes import CDLL, c_void_p, c_char_p, c_size_t
import json
from pathlib import Path
from build import HERE, MODELS, DESIGNS


class Axis:
    def __init__(self, dll):
        self.dll=lib=CDLL(str(Path(dll).resolve()))
        lib.cnc_create.restype=c_void_p
        lib.cnc_command.argtypes=[c_void_p,c_char_p,c_size_t]
        lib.cnc_command.restype=c_char_p
        lib.cnc_destroy.argtypes=[c_void_p]
        lib.cnc_destroy.restype=None
        self.ptr=lib.cnc_create()
        if not self.ptr:
            raise RuntimeError('Could not initialize AXIS')

    def __call__(self, **request):
        text=json.dumps(request).encode('utf8')
        answer=json.loads(self.dll.cnc_command(self.ptr,text,len(text)))
        if 'error' in answer:
            raise ValueError(answer['error'])
        return answer

    def close(self):
        self.dll.cnc_destroy(self.ptr)


def setup_for(axis,key):
    settings=axis(op='example',id=0)['setup']
    check=json.loads((MODELS/key/'check.json').read_text(encoding='utf8'))
    x,y,z=check['size']
    circular=key in ('impeller','gear','barrel')
    if circular:
        x=y=max(x,y)+2
    settings.update(width=x,depth=y,height=z,round=circular,pitch=.25,jaw=4,parallels=False)
    return settings


def main():
    ap=argparse.ArgumentParser()
    ap.add_argument('--dll',default=HERE.parents[1]/'build/windows/x64/runner/Release/cnc_engine.dll')
    args=ap.parse_args()
    axis=Axis(args.dll)
    try:
        results={}
        for key in DESIGNS:
            setup=setup_for(axis,key)
            job=axis(op='reference',setup=setup,path=str(MODELS/key/(key+'.stl')),
                     code='G90 G21 G17\nG0 Z12\nM30')
            assert job.get('model') and job['ended']
            results[key]=dict(reference_loaded=True,stock_mm=[setup[k] for k in ('width','depth','height')],
                              round=setup['round'],pitch_mm=setup['pitch'],stl_size_mm=job['model'])
            print(key,job['model'],flush=True)
        (HERE/'axis-import.json').write_text(json.dumps(results,indent=2)+'\n',encoding='utf8')
    finally:
        axis.close()


if __name__=='__main__':
    main()

