"""Recheck previous shoulder locations and three reverse chamfers against STEP."""
import FreeCAD
import Part
import numpy as np
from verify_axis514 import CAD, BOSSES, measure, stats, probe_rims, PRIOR
from verify_axis515 import DLL, OUT, read, digest, json_save, Replay, program_hash


def reverse_rims(a, faces, shift):
    result = []
    for fid in (62, 76, 9):
        face = faces[fid - 1]
        assert isinstance(face.Surface, Part.Cone)
        u0, u1, v0, v1 = face.ParameterRange
        assert abs(u1-u0-2*np.pi) < 1e-7 and abs(face.BoundBox.ZMin) < 1e-7
        samples = []
        for u in np.linspace(u0, u1, 120, endpoint=False):
            for v in np.linspace(v0, v1, 100, endpoint=False) + (v1-v0)/200:
                p = face.valueAt(u, v)
                n = face.normalAt(u, v)
                assert abs(n.z + 2**-.5) < 1e-6
                samples.append([*(np.array(list(p)) - shift), *n])
        result.append(dict(face=fid, **stats(a, samples)))
        print('rear', fid, result[-1], flush=True)
    return result


def long_wall(a, faces, shift):
    # Outer partial cylinder at the long boss. STEP face 15, sampled across
    # the complete 16 mm wall including both ends of the reverse overlap.
    face = faces[14]
    assert isinstance(face.Surface, Part.Cylinder) and abs(face.Surface.Radius-19) < 1e-6
    u0, u1, v0, v1 = face.ParameterRange
    points = []
    for u in np.linspace(u0, u1, 400, endpoint=False)+(u1-u0)/800:
        for v in np.linspace(v0, v1, 80, endpoint=False)+(v1-v0)/160:
            p, n = face.valueAt(u, v), face.normalAt(u, v)
            assert abs(n.z) < 1e-6
            points.append([*(np.array(list(p)) - shift), *n])
    return stats(a,points)


def main():
    ref = read(PRIOR / 'boss/measurements.json')
    part = read(OUT / 'rocker.json')
    assert part['engine'] == digest(DLL)
    assert part['step']['step'] == ref['step'] == digest(CAD/'rocker.step')
    faces = Part.read(str(CAD/'rocker.step')).Faces
    shift = np.array(ref['offset'])
    a = Replay(DLL)
    try:
        j = a(op='workpiece', key='rocker', optimized=True)
        assert program_hash(j) == part['hash']
        v = a(op='verify')
        assert not v['alarm'] and v['solid'] == part['report']['solid']
        wall = long_wall(a,faces,shift)
        print('outer R19',wall,flush=True)
        assert not wall['left'] and not wall['gouge'] and not v['normal']['high']
        back = reverse_rims(a, faces, shift)
        front = probe_rims(a, faces, shift)
        base = [measure(a, faces, shift, boss) for boss in BOSSES]
        all_rows = back + front + [s[k] for s in base for k in ('wall', 'bevel', 'flat')]
        summary = dict(engine=part['engine'], program=part['hash'], step=ref['step'],
                       reverse=back, top=front, shoulders=base,
                       samples=sum(r['n'] for r in all_rows), low=min(r['low'] for r in all_rows),
                       high=max(r['high'] for r in all_rows), left=sum(r['left'] for r in all_rows),
                       deep=sum(r['gouge'] for r in all_rows))
        # Rebuild the control without the last NC arc, keeping the very same
        # engine, tool table, reference, fixture, and replay parameters.
        prefix, marker, _ = j['code'].partition('(LONG ARM CURVED WALL FINISH)')
        assert marker
        from verify_hotspots515 import locate
        model = Part.read(str(CAD/'rocker.step')).Solids[0]
        def sample_region(source):
            rc, pts = locate(model, Part.makeCompound(model.Faces), FreeCAD.Vector(*shift),
                             'mesh','left',source['point'], source['signed_mm'])
            assert rc['face']==15 and len(pts)==81
            return pts
        original=a(op='load', setup=j['setup'], code=prefix+'M30\n',retain=True,keep_target=True)
        control=a(op='verify')
        assert not control['alarm'] and control['normal']['high']>0
        patch=sample_region(control['normal']['left'])
        prior=long_wall(a,faces,shift)
        before=stats(a,patch)
        a(op='load',setup=j['setup'],code=j['code'],retain=True,keep_target=True)
        assert a(op='verify')['solid']==v['solid']
        after=stats(a,patch)
        assert prior['left'] and before['left'] and not after['left'] and not after['gouge']
        summary['outer']=dict(original=program_hash(original), before=prior, after=wall,
            area_before=before,area_after=after, control_normal=control['normal'],
            final_normal=v['normal'])
        print('R19 control', prior['left'], wall['left'], 'hot region',before['left'], after['left'])
        json_save(OUT/'rocker-probes.json', summary)
        print({k:summary[k] for k in ['samples','low','high','left','deep']})
        assert summary['samples'] == 164520 and not summary['left'] and not summary['deep']
    finally:
        a.close()


if __name__ == '__main__':
    main()
