"""Infer a local ball-end envelope without changing AXIS tolerances or tool limits."""
from math import acos, asin, ceil, cos, degrees, floor, radians, sin, sqrt

import numpy as np

from .candidates import require
from .proposals import mesh
from .reach import obstruction, unit
from .replay import NativeError, digest

# Planning setback is larger than the existing 0.002 mm continuous sweep guard.
SETBACK = .004


def dimensions(witness, left, reference):
    """Two tangent planes constrain the residual ridge of a continuously swept ball."""
    c = witness['cosine']
    require(-1 < c < 0 and left > SETBACK, 'unsupported contact geometry')
    sine = sqrt((1 + c) / 2)
    # At the bisector the distance to either plane of the uncut ridge is
    # setback + R*(1-sin(half_angle)). This is a local model, not a release test.
    upper = 2 * (left - SETBACK) / (1 - sine)
    # Ten percent reserve. Round down on a 0.01 mm diameter grid.
    tip = floor(90 * upper) / 100
    require(0 < tip < reference['diameter'], 'no smaller tip on design grid')
    # Limit radial growth of the conical flute. Keep installed gauge and holder dimensions.
    taper = ceil(2 * reference['taper']) / 4
    min_tilt = degrees(asin(-c)) + taper
    tilt = ceil(min_tilt + 1)
    reach = (-witness['point'][2] + SETBACK) / cos(radians(tilt))
    return dict(wedge_deg=degrees(acos(-c)), upper_diameter_mm=upper, diameter_mm=tip,
                half_taper_deg=taper, min_tilt_deg=min_tilt, trial_tilt_deg=tilt,
                axial_reach_mm=reach, flute_clears_plane=reference['flute'] >= reach,
                model_left_mm=SETBACK + tip * .5 * (1 - sine))


def local_contact(triangles, witness, diameter):
    """Solve both offset plane equations and check the finite tangency points."""
    faces = triangles[witness['faces']]
    n = unit(np.cross(faces[:, 1] - faces[:, 0], faces[:, 2] - faces[:, 0]))
    point = np.asarray(witness['point'])
    distance = np.einsum('ij,ij->i', n, point - faces[:, 0])
    require(np.allclose(distance, witness['distance_mm'], rtol=0, atol=1e-7), 'stale contact')
    r = diameter / 2
    change = n.T @ np.linalg.solve(n @ n.T, (r + SETBACK) - distance)
    centre = point + change
    feet = centre - n * (r + SETBACK)
    edge = np.roll(faces, -1, axis=1) - faces
    margins = np.einsum('ijk,ik->ij', np.cross(edge, feet[:, None] - faces), n)
    return dict(tangent_on_faces=bool(np.all(margins >= -1e-9)),
                radial_overlap_mm=float(r - np.linalg.norm(change)))


def validate(axis, source, tool):
    """Only canonical, registered assemblies may leave this function as candidates."""
    setup = source['setup']
    trial = dict(setup, tools=setup['tools'] + [tool])
    try:
        job = axis('load', geometry=source['geometry'], setup=trial, code='G0 Z26\nG0 Z25\nM30\n')
    except NativeError as exc:
        return None, str(exc)
    require(job['setup'] == trial, 'native tool or setup changed')
    return dict(source, setup=trial), None


def infer(axis, source, regions):
    setup = source['setup']
    require(len(setup['tools']) < setup['drive']['pockets'], 'no free pocket')
    w = obstruction(source, regions)
    require(w and w['project'] == digest(source), 'no certified local obstruction')
    template = min((t for t in setup['tools'] if t['profile'] == 'standard' and t['ball']
                    and t['taper'] > 0), key=lambda t: t['diameter'])
    d = dimensions(w, setup['tolerance']['left_mm'], template)
    available = set(range(1, setup['drive']['pockets'] + 1)) - {t['id'] for t in setup['tools']}
    require(available, 'no unassigned tool id')
    proposed = dict(template, id=min(available), diameter=float(np.float32(d['diameter_mm'])),
                    taper=float(np.float32(d['half_taper_deg'])))
    facets = mesh(source['geometry'])
    report = dict(parent=digest(source), witness=w, dimensions=d, proposed=proposed,
                  projected=local_contact(facets, w, proposed['diameter']),
                  reference=local_contact(facets, w, template['diameter']))
    candidate, reason = validate(axis, source, proposed)
    report['native_rejection'] = reason
    if candidate is None:
        # Keep the actual accepted diameter. This may improve neighbouring stock only.
        # Never use a larger fictitious body diameter to register a micro tip.
        fallback = dict(proposed, diameter=template['diameter'])
        require(fallback['taper'] < template['taper'] and
                all({**t, 'id': fallback['id']} != fallback for t in setup['tools']),
                'no new assembly')
        candidate, error = validate(axis, source, fallback)
        require(candidate is not None, error or 'rejected alternative')
    actual = candidate['setup']['tools'][-1]
    report.update(registered=actual, tool_change_only=candidate['code'] == source['code'],
                  obstruction_remains=obstruction(candidate, regions) is not None)
    return candidate, report
