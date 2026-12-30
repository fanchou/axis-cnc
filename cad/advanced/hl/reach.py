"""Sufficient local obstruction test for the current cutter envelopes.

Work with solids contained IN the cutter. A collision of an inner solid is a
necessary obstruction. Failure to exhibit one is inconclusive, never a pass.
"""
from math import hypot, sqrt

import numpy as np

from .proposals import mesh
from .replay import digest

R, H = .18, .365
BOUND = hypot(2 * R, H)
EPS = 1e-7


def unit(v):
    return v / np.maximum(1e-20, np.linalg.norm(v, axis=-1, keepdims=True))


def cylinder_obstructed(c, distance):
    """Cover ALL axial orientations by interval subdivision of x=a.n1, y=a.n2.

    At a touched point a flat cutter contains an axial cylinder (R,H), with
    unknown base-centre offset u perpendicular to a and |u| <= R. Avoiding
    both planes requires d1+d2 >= R*(s1+s2-|P(n1+n2)|) + H*(x- + y-)
    where P projects perpendicular to a, si=|P(ni)|, x-=max(0,-x).
    """
    stack = [(-1., 1., -1., 1., 0)]
    boxes, lower = 0, float('inf')
    while stack:
        l, h, m, k, depth = stack.pop()
        boxes += 1
        if boxes > 50000:
            return None
        # Only discard infeasible projections. |a.(n1+n2)| cannot exceed |n1+n2|.
        small = max(0., l + m, -h - k)
        radicand = 2 + 2*c - small**2
        if radicand < -EPS:
            continue
        # Test feasibility in the 2D Gram ellipse of the two unit normals.
        off = max(0., m - max(c*l, c*h), min(c*l, c*h) - k)
        if max(0., l, -h)**2 + off**2 / (1-c*c) > 1 + EPS:
            continue
        s1 = sqrt(max(0., 1 - max(l*l, h*h)))
        s2 = sqrt(max(0., 1 - max(m*m, k*k)))
        bound = R * (s1 + s2 - sqrt(max(0., radicand))) + H * (max(0., -h) + max(0., -k))
        if bound > distance + EPS:
            lower = min(lower, bound)
            continue
        if depth >= 36:
            return None
        if h - l >= k - m:
            mid = (l+h) / 2
            stack.extend([(l, mid, m, k, depth+1), (mid, h, m, k, depth+1)])
        else:
            mid = (m+k) / 2
            stack.extend([(l, h, m, mid, depth+1), (l, h, mid, k, depth+1)])
    return dict(boxes=boxes, lower_mm=lower) if np.isfinite(lower) else None


def tooling(tools):
    """Return None for any tool outside the model. Do not silently skip an assembly."""
    modes = {}
    for t in tools:
        if t['length'] - t['flute'] < H or t['flute'] < H:
            return None
        if t['profile'] == 'v' and t['taper'] == 0:
            # AXIS rejects A != 0 on V cutters. Their radius never decreases toward the shank.
            modes[t['id']] = 'vertical'
        elif t['profile'] == 'standard' and t['diameter']/2 >= R + .01 and (
                t['taper'] == 0 or (t['ball'] and 0 < t['taper'] <= 2)):
            modes[t['id']] = 'ball_or_flank' if t['ball'] else 'flat'
        else:
            return None
    return modes or None


def obstruction(project, regions):
    """Find a surviving point whose whole local wedge is bounded by actual finite facets."""
    cutters = tooling(project['setup']['tools'])
    if cutters is None or not regions['spans']:
        return None
    t = mesh(project['geometry'])
    normals = unit(np.cross(t[:, 1]-t[:, 0], t[:, 2]-t[:, 0]))
    spans = np.asarray(regions['spans'], dtype=float)
    left = project['setup']['tolerance']['left_mm']
    if left != regions['left_mm'] or not np.isfinite(spans).all():
        return None
    # Look for a horizontal base meeting a re-entrant flank. No keyed CAD points.
    planes = np.where(normals[:, 2] > 1 - 1e-12)[0]
    edges = {}
    for i in planes:
        for j in range(3):
            edges[tuple(t[i, j]), tuple(t[i, j-1])] = int(i)
    found = []
    for i in np.where((normals[:, 2] < -.3) & (normals[:, 2] > -.95))[0]:
        for j in range(3):
            p, q = t[i, j-1], t[i, j]
            k = edges.get((tuple(p), tuple(q)))
            if k is None:
                continue
            n, v = normals[k], normals[i]
            # The triangles must bound the positive half-space of the *other* plane.
            if (t[i]-p).dot(n).max() <= EPS or (t[k]-p).dot(v).max() <= EPS:
                continue
            candidates = spans[(spans[:, 2] >= p[2]+left-EPS) &
                               (spans[:, 2] < p[2]+left+.01) &
                               (spans[:, 3]-spans[:, 2] > .012)]
            if not len(candidates):
                continue
            xyz = candidates[:, :3].copy()
            xyz[:, 2] += .005
            dist = (xyz-p) @ v
            axis = unit(q-p)
            u = (xyz-p) @ axis
            ids = np.where((dist > left+.004) & (dist < .09) &
                           (u > 0) & (u < np.linalg.norm(q-p)))[0]
            for index in ids:
                w = xyz[index]
                # First exit from the wedge must land on one of these two triangles:
                # the other two edges of either triangle are outside the entire test ball.
                margin = float('inf')
                for face in (k, int(i)):
                    for z in range(3):
                        a, b = t[face, z-1], t[face, z]
                        if (np.array_equal(a, p) and np.array_equal(b, q)) or (
                                np.array_equal(a, q) and np.array_equal(b, p)):
                            continue
                        inward = np.cross(normals[face], unit(b-a))
                        margin = min(margin, float((w-a) @ inward))
                if margin <= BOUND + EPS:
                    continue
                d1, d2, c = float((w-p) @ n), float((w-p) @ v), float(n @ v)
                if d1 <= left+EPS or d2 <= left+EPS or not -.96 < c < -.29:
                    continue
                # Spherical nose contains an R-ball covering w. A flank contact contains
                # an R-disk through w extruded H toward the shank. For the V cutter use
                # only the axial line above w (also check the flipped Z orientation).
                ball = R * (2 - sqrt(2+2*c))
                if ball <= d1+d2+EPS or d2+H*v[2] >= -EPS or d1-H*n[2] >= -EPS:
                    continue
                found.append((d1+d2, dict(faces=[k, int(i)], point=w.tolist(),
                              span=candidates[index].tolist(), distance_mm=[d1, d2],
                              margin_mm=margin, radius_mm=BOUND, cosine=c, ball_lower_mm=ball)))
    for distance, row in sorted(found, key=lambda pair: pair[0]):
        result = cylinder_obstructed(row['cosine'], distance + .01)
        if result:
            return dict(project=digest(project), tools=cutters, cylinder=result, **row)
    return None
