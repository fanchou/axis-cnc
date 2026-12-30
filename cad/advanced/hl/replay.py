"""A fresh native session per operation, with a killable process boundary."""
import ctypes as ct
import hashlib
import json
import math
from pathlib import Path
import subprocess
import sys
import time


def encode(value):
    return json.dumps(value, sort_keys=True, ensure_ascii=False, allow_nan=False,
                      separators=(',', ':')).encode()


def digest(value):
    return hashlib.sha256(encode(value)).hexdigest()


def file_hash(path):
    with open(path, 'rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


class NativeError(Exception):
    pass


class Axis:
    def __init__(self, lib):
        dll = self.dll = ct.CDLL(str(Path(lib).resolve()))
        dll.cnc_create.restype = ct.c_void_p
        dll.cnc_command.argtypes = [ct.c_void_p, ct.c_char_p, ct.c_size_t]
        dll.cnc_command.restype = ct.c_char_p
        dll.cnc_destroy.argtypes = [ct.c_void_p]
        dll.cnc_destroy.restype = None

    def __enter__(self):
        self.ptr = self.dll.cnc_create()
        if not self.ptr:
            raise RuntimeError('AXIS renderer initialization failed')
        return self

    def __exit__(self, *args):
        self.dll.cnc_destroy(self.ptr)

    def __call__(self, op, **kwargs):
        data = encode(dict(op=op, **kwargs))
        reply = json.loads(self.dll.cnc_command(self.ptr, data, len(data)))
        if isinstance(reply, dict) and 'error' in reply:
            raise NativeError(reply['error'])
        return reply


def project(axis, job):
    return dict(setup=job['setup'], code=job['code'], geometry=axis('geometry'))


def inspect(axis, source, start=None, probes=None, *, segmented=False, air_from=None):
    mode = dict(segmented=True) if segmented else {}
    job = axis('load', setup=source['setup'], code=source['code'], geometry=source['geometry'], **mode)
    if job['code'] != source['code'] or job['setup'] != source['setup']:
        raise ValueError('noncanonical project or changed setup')
    boundaries = []
    if segmented:
        archive = job['execution']
        if archive['executed'] or archive['moves'] != job['segments']:
            raise ValueError('invalid segmented load')
        for _ in range(archive['pages']):
            page = axis('advance_segment')
            boundaries.append(page)
            if page['alarm'] is not None:
                break
    report = axis('inspect_all', **({} if air_from is None else dict(air_from=air_from)))
    result = {k: job[k] for k in ('ended', 'total', 'flip', 'custom', 'segments')}
    result.update(project=digest(source), report=report)
    if segmented:
        result.update(segmented=True, boundaries=boundaries)
    if start is not None:
        result['scope'] = axis('rest_scope', from_line=start)
        result['guard'] = axis('sweep_guard', from_line=start, margin_mm=0.002)
    if probes is not None:
        values = axis('normal_probes', points=[r[1:] for r in probes['rows']])
        tol = source['setup']['tolerance']
        if len(values) != len(probes['rows']) or not values:
            raise ValueError('probe coverage')
        result['probes'] = dict(
            hash=digest(probes), count=len(values), unresolved=values.count(None),
            high=sum(v is not None and v > tol['left_mm'] for v in values),
            deep=sum(v is not None and v < -tol['over_mm'] for v in values))
    return result


def isolated(lib, action, timeout, **kwargs):
    """No shell, no inherited renderer, no shared IPW or writable input project."""
    if not math.isfinite(timeout) or timeout <= 0:
        raise TimeoutError('time budget exhausted')
    cmd = [sys.executable, '-m', 'cad.advanced.hl.replay', str(lib), action]
    try:
        proc = subprocess.run(cmd, input=encode(kwargs), capture_output=True, timeout=timeout)
    except subprocess.TimeoutExpired as exc:
        raise TimeoutError(f'{action} exceeded {timeout:.2f}s') from exc
    if proc.returncode:
        raise RuntimeError(f'{action} exited {proc.returncode}: ' +
                           proc.stderr[-1200:].decode(errors='replace'))
    return json.loads(proc.stdout)


def worker(action, lib, data):
    start = time.monotonic()
    with Axis(lib) as axis:
        if action == 'inspect':
            result = inspect(axis, **data)
        elif action == 'plan':
            from .candidates import plan
            result = plan(axis, **data)
        elif action == 'sample':
            job = axis('workpiece', **data)
            result = project(axis, job)
        elif action == 'import':
            result = project(axis, axis('load', **data))
        elif action == 'suite':
            result = axis('suite')
        else:
            raise ValueError(action)
    return dict(data=result, elapsed_s=time.monotonic() - start, engine=file_hash(lib))


if __name__ == '__main__':
    sys.stdout.buffer.write(encode(worker(sys.argv[2], sys.argv[1], json.load(sys.stdin.buffer))))
