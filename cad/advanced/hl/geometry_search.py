"""Search space for two *frozen* CADs. Millimetres in AXIS final-stock coordinates.

Only used when regenerating candidates. NumPy is optional for packaged regression.
"""
import base64
from collections import defaultdict
from math import atan2, ceil, copysign, cos, degrees, hypot, radians, sin, sqrt

import numpy as np

def rootpaths(tilt=3.2, ball=True, step=0.18, clear=0.003, r=0.2):
    """Tilt from each ear/rib corner. Keep the downhill rim above the 66.99 mm floor."""
    a = radians(tilt)
    h = -66.99263
    zz = h + clear + (r if ball else r * sin(a))
    paths = []
    for sx in (-1, 1):
        for sy in (-1, 1):
            for yw, d in [(19, -1), (25, 1)]:
                x0 = 33 - r - clear
                y0 = yw + d * (r + clear)
                c = degrees(atan2(-sx, d * sy))

                def tip(x, y, z):
                    w = r if ball else 0
                    return [sx * x - w * sin(a) * sin(radians(c)), sy * y - w * sin(a) * cos(radians(c)), z - w * cos(a), tilt, c]

                def add(x, y, u, v, z=zz, t=None):
                    paths.append([tip(x, y, z), tip(u, v, t if t is not None else z)])
                add(x0, y0, x0, y0, zz, -47.9)
                for i in range(18):
                    z = zz + i * 0.18
                    add(x0, y0, x0, y0 + d * 3.6, z)
                for i in range(10):
                    y = y0 + d * i * step
                    add(x0, y, 29.4, y)
                for i in range(9):
                    x = x0 - i * step
                    add(x, y0, x, y0 + d * 3.6)
    return paths


def bevel(c=0.003, r=0.2, dx=0.075):
    paths = []
    h = -66.99263
    for sx in (-1, 1):
        for sy in (-1, 1):
            for x in np.arange(32.8, 34.22, dx):

                def pt(z):
                    y = 37.576633 + (0.70710635 * (x - 33) - 0.13845961 * (z - h) + r * sqrt(1 - 0.13845961 ** 2) + c) / 0.69341874
                    return [sx * x, sy * y, z, 0, 0]
                paths.append([pt(h + c), pt(-23.4)])
    return paths


def strips():
    b = bevel(dx=0.06)
    count = len(b) // 4
    return [sum([line if i % 2 == 0 else line[::-1] for i, line in enumerate(b[j:j + count])], []) for j in range(0, len(b), count)]


def both():
    """Mirror the inner bevel about the centre line of each 16 mm ear."""
    s = strips()
    return s + [[[copysign(82 - abs(x), x), y, z, a, c] for x, y, z, a, c in line] for line in s]


def retract(code):
    """Move both T9 keyway passes inward 1 micron. Preserve their transverse feeds."""
    value = 0.003
    for head, end in [('(KEYWAY MICRO T9 A)', '(HUB REST T10)'), ('(KEYWAY MICRO T9 B)', 'AXIS_FLIP_X')]:
        a = code.index(head)
        b = code.index(end, a)
        tail = code[a:b]
        for old in (2.248, 1.698, 10.048, 9.498):
            tail = tail.replace(f'{old:.6f}', f'{old + 0.002 - value:.6f}')
        code = code[:a] + tail + code[b:]
    return code


def unit(v):
    return v / np.linalg.norm(v, axis=-1, keepdims=True)


def edges(geometry):
    """Find inward creases from oppositely wound neighbours in one 40 degree sector."""
    stl = base64.b64decode(geometry['stl'], validate=True)
    facets = np.frombuffer(stl, offset=84, dtype=[
        ('normal', '<f4', 3), ('vertices', '<f4', (3, 3)), ('attr', '<u2')])
    t = facets['vertices'].copy()
    t[:, :, 2] -= t[:, :, 2].max()
    t = t.astype(float)
    ns = unit(np.cross(t[:, 1] - t[:, 0], t[:, 2] - t[:, 0]))
    adj = {}
    pairs = []
    for i, face in enumerate(t):
        for a in range(3):
            p, q = (face[a - 1], face[a])
            other = adj.pop((tuple(q), tuple(p)), None)
            if other is None:
                adj[tuple(p), tuple(q)] = i
            else:
                nn = ns[i]
                mn = ns[other]
                if np.dot(nn, mn) > 0.87 or np.dot(face[(a + 1) % 3] - p, mn) < 1e-05:
                    continue
                c = (p + q) * 0.5
                if c[2] < -32.15 or np.linalg.norm(c[:2]) < 14.5 or c[2] > -5.5:
                    continue
                if np.linalg.norm(c[:2]) > 25 and abs(c[2] + 32) > 0.01:
                    continue
                if c[2] > -25 and np.linalg.norm(c[:2]) > 18:
                    continue
                if not -5 <= degrees(atan2(c[1], c[0])) < 35:
                    continue
                if mn[2] > nn[2]:
                    nn, mn = (mn, nn)
                pairs.append((p, q, nn, mn))
    return pairs


def curves(geometry, delta=0.011, extra=0, r=0.2, step=0.68):
    ed = edges(geometry)
    # Walk adjacent, similarly oriented creases before interpolating the bitangents.
    incident = defaultdict(list)
    for i, (p, q, n, m) in enumerate(ed):
        incident[tuple(p)].append((i, 1))
        incident[tuple(q)].append((i, -1))

    def mids(n, m):
        return (r + delta) * (n + m) / (1 + n @ m)

    def ends(p, i, n, m):
        c = mids(n, m)
        for j, sgn in incident[tuple(p)]:
            if j != i:
                v, w = ed[j][2:]
                if n @ v > 0.93 and m @ w > 0.93:
                    u = mids(v, w)
                    c = (c + u) / 2
        return c
    paths = []
    used = set()
    for i in range(len(ed)):
        if i in used:
            continue
        chain = [(i, 1)]
        used.add(i)
        for right in [1, -1]:
            while True:
                j, sign = chain[-1 if right == 1 else 0]
                link = ed[j][int(right == sign)]
                n, m = ed[j][2:]
                nxt = [(k, way * right) for k, way in incident[tuple(link)] if k not in used and ed[k][2] @ n > 0.93 and (ed[k][3] @ m > 0.93)]
                if not nxt:
                    break
                used.add(nxt[0][0])
                if right == 1:
                    chain.append(nxt[0])
                else:
                    chain.insert(0, nxt[0])
        path = []
        for j, sign in chain:
            p, q, n, m = ed[j]
            if sign == -1:
                p, q = (q, p)
            l = ends(p, j, n, m)
            u = ends(q, j, n, m)
            if extra:
                l += extra * unit(m - n * (m @ n))
                u += extra * unit(m - n * (m @ n))
            normal = unit(n + m)
            for frac in np.linspace(0, 1, 1 + int(ceil(np.linalg.norm(q - p) / step)))[int(bool(path)):]:
                center = p + l + frac * (q + u - p - l)
                path.append([*center - r * normal, *normal])
        if len(path) >= 2:
            paths.append(path)
    return paths


def replicate(paths):
    # A stays fixed during symmetry replication. C is expressed in the machine frame.
    groups = []
    for i in range(9):
        theta = 40 * i
        c, s = (cos(radians(theta)), sin(radians(theta)))
        for path in paths:
            start = path[0][-1] - theta
            shift = round(start / 360) * 360
            groups.append([[x * c - y * s, y * c + x * s, z, a, b - theta - shift] for x, y, z, a, b in path])
    return groups


def root_curves():
    paths = []
    for rr in [18.378, 18.26, 18.14, 18.02, 17.88, 17.73, 17.58, 17.43, 17.28, 17.23, 17.13]:
        z = -26 - 0.75 * (rr - 17) + 0.206 / 0.8 - 0.2
        if rr == 17.13:
            z = -25.9
        az = max(0, 2.65 * (rr - 17.65) / 0.73)
        path = []
        for t in np.arange(-5.0, 35.01, 1.15):
            ra = radians(t)
            path.append([rr * cos(ra), rr * sin(ra), z, az, -90 - t if az else 0])
        paths.append(path)
    return paths


def hub_wall():
    paths = []
    for theta in np.arange(6, 20.01, 0.51):
        r = radians(theta)
        rr = 18.378
        paths.append([[rr * cos(r), rr * sin(r), -26.955, 2.8, -90 - theta], [rr * cos(r), rr * sin(r), -11.0, 2.8, -90 - theta]])
    return paths


def inner_wall():
    """Each leading wall is planar at 18.6 mm along the 9 degree radial line."""
    p = []
    c = cos(radians(9))
    s = sin(radians(9))
    a = 1.91
    si = sin(radians(a))
    co = cos(radians(a))

    def tip(w, z):
        x = 18.6 - 0.2 - 0.004 + 0.2 * si
        return [x * c - w * s, x * s + w * c, z - 0.2 * co, a, -99.0]
    for z in [-26.76, -26.66, -26.54, -26.39, -25.87, -24.0, -20.0, -16.0, -10.0, -6.0]:
        p.append([tip(w, z) for w in np.linspace(-1.34, 3.45, 14)])
    for w in np.arange(-1.3, 3.45, 0.13):
        z = -26.766 - 0.75 * (hypot(18.396, w) - 18.396)
        p.append([tip(w, z), tip(w, -4.5)])
    return p
