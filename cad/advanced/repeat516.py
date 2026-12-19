"""Recheck M6 reversibility, resize, and independent boss control points."""
import FreeCAD
import sys
from verify_axis516 import DLL,OUT,PROJECTS,read,digest,json_save
import verify_resize515 as resize
import verify_rocker515 as rocker


def main(jobs):
    for script in (resize,rocker):
        script.OUT,script.DLL,script.PROJECTS=OUT,DLL,PROJECTS
    if 'resize' in jobs:
        result=dict(engine=digest(DLL),cases={})
        for key in ('rocker','rose','impeller'):
            result['cases'][key]=resize.check(key)
        json_save(OUT/'resize.json',result)
    if 'rocker' in jobs:rocker.main()
    if 'hotspots' in jobs:
        result=dict(engine=digest(DLL),cases={})
        for key in ('rose','rocker','gear','saddle','yoke','barrel','impeller'):
            ref=read(OUT/(key+'.json'))
            h=read(OUT/(key+'-local.json'))
            assert ref['engine']==result['engine'] and ref['hash']==h['program']
            assert ref['step']['step']==h['step']
            result['cases'][key]=h
        json_save(OUT/'hotspots.json',result)


if __name__=='__main__':main(sys.argv[1:] or ['resize','rocker','hotspots'])
