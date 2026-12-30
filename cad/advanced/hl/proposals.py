"""Residual-driven contact traces. This module never emits NC or certifies clearance."""
import base64

import numpy as np

from .candidates import require


def mesh(geometry):
    """The embedded AXIS workpieces use binary STL centred in XY and referenced to top Z."""
    stl = base64.b64decode(geometry['stl'], validate=True)
    require(len(stl) >= 84 and len(stl) == 84 + 50 * int.from_bytes(stl[80:84], 'little'),
            'invalid binary STL')
    facets = np.frombuffer(stl, offset=84, dtype=[
        ('normal', '<f4', 3), ('vertices', '<f4', (3, 3)), ('attr', '<u2')])
    t = facets['vertices'].copy()
    require(t.size and np.isfinite(t).all(), 'invalid facets')
    lower, upper = t.min(axis=(0, 1)), t.max(axis=(0, 1))
    t[:, :, :2] -= (upper[:2] + lower[:2]) * .5
    t[:, :, 2] -= upper[2]
    return t.astype(float)


def dot(x, y):
    return np.einsum('...i,...i->...', x, y)


def nearest(faces, p):
    """Closest point on finite triangles, including the edges of a crease."""
    a, b, c = faces.transpose(1, 0, 2)
    edges = np.roll(faces, -1, axis=1) - faces
    n = np.cross(b - a, c - a)
    norm2 = dot(n, n)
    unit = n / np.sqrt(np.maximum(1e-24, norm2))[:, None]
    height = dot(p - a, unit)
    plane = p - height[:, None] * unit
    u = dot(np.cross(edges, p - faces), unit[:, None, :])
    inside = (u.min(axis=1) >= -1e-10) & (norm2 > 1e-24)
    ratio = dot(p - faces, edges) / np.maximum(dot(edges, edges), 1e-24)
    points = faces + np.clip(ratio, 0, 1)[:, :, None] * edges
    squared = dot(points - p, points - p)
    closest = points[np.arange(len(a)), squared.argmin(axis=1)]
    closest[inside] = plane[inside]
    i = dot(closest - p, closest - p).argmin()
    return closest[i], unit[i]


def station(patch, sample, radius, clearance):
    """Iteratively push out of nearby walls. The native solver still screens every pose."""
    foot, normal = nearest(patch, sample)
    vec = sample - foot
    length = np.linalg.norm(vec)
    if length > 1e-8 and vec @ normal > 0:
        normal = vec / length
    center = foot + (radius + clearance) * normal
    for _ in range(12):
        touch, outward = nearest(patch, center)
        v = center - touch
        dist = np.linalg.norm(v)
        if dist >= radius + clearance - 1e-6 and v @ outward > 0:
            if np.linalg.norm(sample - center) > radius + 1e-6:
                return None
            return [*(center - radius * normal), *normal]
        if dist > 1e-8 and v @ outward > 0:
            outward = v / dist
        center = touch + (radius + clearance) * outward
    return None


def propose(triangles, spans, diameter, pitch, *, budget=64, clearance=.005,
            cross=False, reach=2., avoid=()):
    """Emphasize tall residuals, then use local PCA to follow or cross the ridge."""
    require(1 <= budget <= 256 and .002 < clearance <= .02 and 0 < pitch <= diameter
            and 1 <= reach <= 5, 'invalid search budget')
    if not spans:
        return [], []
    m = np.asarray(spans, dtype=float)
    require(m.ndim == 2 and m.shape[1] == 4 and np.isfinite(m).all() and
            np.all(m[:, 3] > m[:, 2]), 'invalid residuals')
    radius = diameter * .5
    height = m[:, 3] - m[:, 2]
    xyz = np.column_stack((m[:, :2], (m[:, 2] + m[:, 3]) * .5))
    lo, hi = triangles.min(axis=1), triangles.max(axis=1)
    used = np.zeros(len(m), dtype=bool)
    for point in avoid:
        used |= dot(xyz - point, xyz - point) < diameter**2
    curves, seeds = [], []
    # Cap both seed attempts and paths. No extrapolation outside the sampled patch.
    attempts = 0
    for i in np.argsort(-height, kind='stable'):
        if used[i]:
            continue
        if attempts >= budget * 5 or len(curves) >= budget:
            break
        attempts += 1
        p = xyz[i]
        relative = xyz - p
        d2 = dot(relative, relative)
        used |= d2 < (diameter * 1.4)**2
        span = max(diameter, pitch * reach)
        bound = span + diameter * 2
        patch = triangles[np.all((lo <= p + bound) & (hi >= p - bound), axis=1)]
        if not len(patch):
            continue
        foot, n = nearest(patch, p)
        local = relative[d2 < (span * 2)**2]
        tangent = local - (local @ n)[:, None] * n
        if len(local) > 1 and np.linalg.norm(tangent) > 1e-8:
            direction = np.linalg.eigh(tangent.T @ tangent)[1][:, -1]
        else:
            direction = np.cross(n, np.eye(3)[np.argmin(abs(n))])
        if cross:
            direction = np.cross(n, direction)
        length = np.linalg.norm(direction)
        if length < 1e-9:
            continue
        direction /= length
        if direction[np.argmax(abs(direction))] < 0:
            direction *= -1
        # Keep a usable centre even for isolated or very tall excess intervals.
        path = []
        for s in np.linspace(-span, span, 5):
            pose = station(patch, p + s * direction, radius, clearance)
            if pose is None:
                if len(path) >= 2:
                    break
                path = []
            else:
                path.append(pose)
        if len(path) >= 2:
            curves.append(path)
            seeds.append(p.tolist())
    return curves, seeds
