"""Locate directional extremes on the original STEP and test local normals.

These extra samples explain individual flags. They never override the global
or lateral pass criteria. Edges and ambiguous nearest faces remain unresolved.
"""
import FreeCAD as App
import Part
from verify_axis515 import (OUT, MODELS, ROOT, EXTRA, PROJECTS, DLL, read,
                            json_save, Replay, digest, program_hash)


def extremes(report):
    for label, row in [('Z', report['solid']), ('X', report['lateral']['x']),
                       ('Y', report['lateral']['y']), ('local', report['adaptive'])]:
        for kind, check in [('left', 'high'), ('over', 'deep')]:
            if row[check]:
                yield label, kind, row[kind+'_at'], row['max_'+kind]
    normal = report['normal']
    for kind, check in [('left', 'high'), ('over', 'deep')]:
        p = normal.get(kind)
        if normal[check] and p:
            yield 'mesh', kind, p['point'], abs(p['signed_mm'])


def offsets(face, uv):
    # Perturb a surface parameter by an estimated arclength. No points
    # outside the trimmed face or across a seam are accepted.
    u0, u1, v0, v1 = face.ParameterRange
    x = face.valueAt(*uv)
    for axis, span in enumerate([u1-u0, v1-v0]):
        duv = list(uv)
        h = span * .000001
        if h <= 0:
            return []
        duv[axis] += h
        speed = (face.valueAt(*duv)-x).Length/h
        if speed < 1e-8:
            return []
        yield [d/speed for d in [0., -.025, .025, -.075, .075, -.15, .15, -.3, .3]]


def locate(solid, shell, shift, axis, kind, xyz, span):
    pos = App.Vector(*xyz)+shift
    distance, pairs, info = shell.distToShape(Part.Vertex(pos))
    item = dict(axis=axis, kind=kind, xyz=xyz, original_mm=span,
                midpoint_distance_mm=distance, result='unresolved')
    if len(info)!=1 or info[0][0]!='Face':
        return item, []
    # distToShape uses zero-based face indices. The STEP report uses one-based IDs.
    _, index, uv, *_ = info[0]
    f = solid.Faces[index]
    assert (f.valueAt(*uv)-pairs[0][0]).Length < 1e-5
    normal = f.normalAt(*uv)
    item.update(face=index+1, point=list(pairs[0][0]-shift), normal=list(normal))
    if axis in ('X','Y','Z','local'):
        i = {'X':0,'Y':1,'Z':2,'local':2}[axis]
        item['abs_dot'] = abs(list(normal)[i])
    delta = list(offsets(f,uv))
    if len(delta)!=2:
        return item, []
    points=[]
    u0,u1,v0,v1=f.ParameterRange
    for du in delta[0]:
        for dv in delta[1]:
            u,v=uv[0]+du, uv[1]+dv
            if not (u0<=u<=u1 and v0<=v<=v1):
                continue
            p=f.valueAt(u,v)
            if not f.isInside(p,1e-6,True):
                continue
            n=f.normalAt(u,v)
            if abs(n.Length-1.)<1e-6:
                points.append([*(p-shift),*n])
    if points and (App.Vector(*points[0][:3])-App.Vector(*item['point'])).Length>1e-5:
        return item, []
    return item, points


def inspect(key, engine, active=None):
    ref=read(OUT/(key+'.json'))
    assert engine==ref['engine']
    file=PROJECTS/(key+'.axis')
    assert digest(file)==ref['project']
    step=(OUT/'import' if key in EXTRA else MODELS)/key/(key+'.step')
    probes=read((OUT/'probes' if key in EXTRA else ROOT/'reports/precision/step')/(key+'.json'))
    assert digest(step)==probes['step']==ref['step']['step']
    solid=Part.read(str(step)).Solids[0]
    shell=Part.makeCompound(solid.Faces)
    shift=App.Vector(*probes['offset'])
    groups=[]
    pts=[]
    for values in extremes(ref['report']):
        row, points=locate(solid,shell,shift,*values)
        row.update(count=len(points), start=len(pts))
        groups.append(row)
        pts.extend(points)
    if pts and active is not None:
        measured=active(op='normal_probes',points=pts)
        assert len(measured)==len(pts)
    elif pts:
        a=Replay(DLL)
        try:
            job=a(op='load',**read(file))
            assert program_hash(job)==ref['hash']
            v=a(op='verify')
            assert not v['alarm'] and v['solid']==ref['report']['solid']
            measured=a(op='normal_probes',points=pts)
            assert len(measured)==len(pts)
        finally:
            a.close()
    else:
        measured=[]
    limit=ref['setup']['tolerance']
    for row in groups:
        start=row['start']
        seq=measured[start:start+row['count']]
        good=[d for d in seq if d is not None]
        row.update(center=seq[0] if seq else None,low=min(good,default=None),
                   high=max(good,default=None),miss=len(seq)-len(good),
                   failed=sum(d>limit['left_mm'] or d < -limit['over_mm'] for d in good))
        if row['failed']:
            row['result']='outside'
        elif len(good)==len(seq) and good:
            row['result']='within'
        print(key,row['axis'],row['kind'],row.get('face'),row['count'],row['failed'],
              row['miss'],row['center'],flush=True)
    return dict(program=ref['hash'],step=probes['step'],groups=groups,points=pts,measured=measured)


def main():
    result=dict(engine=digest(DLL), cases={})
    for key in ('rose','rocker','gear','saddle','yoke','barrel','impeller'):
        result['cases'][key]=inspect(key,result['engine'])
        json_save(OUT/'hotspots.json',result)


if __name__=='__main__':
    main()
