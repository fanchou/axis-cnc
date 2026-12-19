"""Screen ball-tip access on the outstanding independent STEP points.
Never post toolpaths from inspection points or count accessibility as a pass.
"""
import FreeCAD
import numpy as np
from verify_axis521 import OUT, ROOT, DLL, Replay, project, read, json_save, program_hash, digest

def directions():
    ac=np.array([(0.,0.)]+[(a*2.5,c) for a in range(1,15) for c in range(-180,180,5)])
    a,c=np.radians(ac).T
    return ac,np.c_[np.sin(a)*np.sin(c),np.sin(a)*np.cos(c),np.cos(a)]

def screen(a,tool,records):
    ac,axes=directions()
    r=tool['diameter']*.5
    # Use one trial centre per design point. No offset to fit previous measurements.
    band=.015
    rays=[]
    windows=[]
    for rec in records:
        normal=np.array(rec['normal'])
        assert abs(np.linalg.norm(normal)-1.)<1e-6
        center=np.array(rec['xyz'])+normal*(r+band)
        # Positive normal projection retains the contact on the active hemisphere.
        # A tangent on the cylinder would need a different strategy.
        face=axes@normal>.001
        windows.append(np.flatnonzero(face))
        rays.extend(np.c_[np.tile(center,(face.sum(),1)),axes[face]].tolist())
    hits=np.array(a(op='ball_contacts',radius=r+.005,rays=rays),dtype=float)
    cursor=0
    for rec,ids in zip(records,windows):
        h=hits[cursor:cursor+len(ids)]
        cursor+=len(ids)
        good=np.isfinite(h)&(h<=0.)
        choices=ids[good]
        entry=dict(ball_radius_mm=r,hemisphere=len(ids),free=len(choices),obstructed=int((h>0).sum()),no_hit=int(np.isnan(h).sum()))
        # 0 outside the active ball, 1 obstructed, 2 open, 3 no mesh hit.
        codes=np.zeros(len(ac),dtype=np.uint8)
        codes[ids]=np.where(np.isnan(h),3,np.where(h>0,1,2))
        entry['mask']=''.join(str(x) for x in codes)
        if len(choices):
            entry['min_tilt_deg']=float(ac[choices,0].min())
        assert entry['free']+entry['obstructed']+entry['no_hit']==len(ids)
        rec['tools'][str(tool['id'])]=entry
    assert cursor==len(hits)

def main():
    reference=read(OUT/'impeller.json')
    limits=reference['setup']['tolerance']
    probes=read(ROOT/'reports/precision/step/impeller.json')
    assert probes['step']==reference['step']['step'] and len(probes['rows'])==len(reference['probes'])
    records=[]
    for index,(row,d) in enumerate(zip(probes['rows'],reference['probes']),1):
        if d is not None and -limits['over_mm']<=d<=limits['left_mm']:continue
        records.append(dict(point=index,face=row[0],xyz=row[1:4],normal=row[4:7],error_mm=d,tools={}))
    engine=Replay(DLL)
    try:
        j=engine(op='load',**read(project('impeller')))
        assert program_hash(j)==reference['hash'] and digest(DLL)==reference['engine']
        for tool in j['setup']['tools']:
            if tool['ball']:screen(engine,tool,records)
    finally:engine.close()
    data=dict(engine=reference['engine'],program=reference['hash'],standoff_mm=.015,margin_mm=.005,
        angles_per_point=len(directions()[0]),angles=directions()[0].tolist(),records=records)
    import json
    json_save(OUT/'access.json',data)
    template=(ROOT/'cad/advanced/access521.html').read_text(encoding='utf8')
    (OUT/'access.html').write_text(template.replace('__DATA__',json.dumps(data,ensure_ascii=False,allow_nan=False)),encoding='utf8')
    for rec in records:
        print(rec['point'],rec['face'],[(t,q['free'],q.get('min_tilt_deg'),q['no_hit']) for t,q in rec['tools'].items()])
    print('ball pairs',sum(q['hemisphere'] for rec in records for q in rec['tools'].values()))
if __name__=='__main__':main()


