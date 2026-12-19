"""Rebuild the three catalog plans in memory without touching the user's CAD."""
import FreeCAD  # Initialize before importing OCCT or the CAD scripts.
from hashlib import sha256
import os

import solid_cam
import rest_cam
from verify_workpieces import MODELS
from verify_axis510 import OUT, DLL, REVISED, read, json_save, digest


def run():
    report=read(OUT/'summary.json')
    assert report['engine']==digest(DLL)
    os.environ['AXIS_CAM_DLL']=str(DLL)
    checks={}
    for k in sorted(REVISED):
        path=MODELS/k
        old=read(path/'cam.json')
        job=rest_cam.apply(k,solid_cam.plan(path/(k+'.stl'),solid_cam.JOBS[k]))
        proof=dict(same_code=old['code']==job['code'],same_setup=old['setup']==job['setup'],
                   sha256=sha256(job['code'].encode()).hexdigest())
        assert proof['same_code'] and proof['same_setup'],k
        assert proof['sha256']==report['cases'][k]['code_hash'],k
        checks[k]=proof
        print(k,proof,flush=True)
    json_save(OUT/'regenerated.json',checks)


if __name__=='__main__':
    run()
