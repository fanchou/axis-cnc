"""Release archive tests. Run from the project root using the FreeCAD Python."""
import base64
import hashlib
import json
import math
import statistics
import time
import zipfile
from pathlib import Path
from verify_workpieces import Replay, digest, json_save


def check_cuts(axis):
    # Test actual FFI requests against the distributed DLL and nominal tooling.
    setup = axis(op='example', id=0)['setup']
    setup['tools'][0]['diameter'] = 10
    setup['tools'][1]['diameter'] = 6

    def job(code):
        return axis(op='load', setup=setup, code=code)

    def verify(code):
        job(code)
        return axis(op='verify')

    metrics = {}
    for label, code, analytical, tol in [
        ('pocket', 'G21 G90 G17\nG0 X-20 Z3\nM3 S7500\nG1 Z-5 F500\nG91 X40\nG90 G0 Z5\nM30\nG41',
         (400 + 25 * math.pi) * 5, .005),
        ('ball', 'T2 M6\nM3 S10000\nG1 Z-3 F120\nG0 Z10', 18 * math.pi, .005),
        ('peck', 'S12000 M3\nG98 G83 Z-12 R2 Q3 X-12 F250\nX12\nG80\nM5 M30', 600 * math.pi, .01),
    ]:
        result = verify(code)
        assert result['alarm'] is None and abs(result['removed'] / analytical - 1) < tol, label
        metrics[label] = dict(removed=result['removed'], theoretical=analytical)

    for code in ['G0 Z-25', 'G1 Z-15 F200', 'M4 S3000\nG1 Z-5 F300']:
        result = verify(code)
        assert 0 <= result['alarm']['xyz'][2] < .001 and result['removed'] == 0
    alarm = verify('M3 S6000\nG0 X-90\nZ-4\nX90')['alarm']
    assert alarm['line'] == 4 and abs(alarm['xyz'][0] + 67) < .3
    metrics['mid_motion_stop'] = alarm
    for code, reason in [('G1 Z-31 F400', '刀杆'), ('G0 X155', '行程'), ('G0 X68\nZ-28', '夹爪'),
                         ('G0 X98\nZ-40', '工作台'), ('G0 A60', '摆角')]:
        assert reason in verify('M3 S5000\n' + code)['alarm']['reason'], reason

    helix = job('G21 G90\nG0 X15 Z1\nM3 S5500\nG3 I-15 J0 Z-5 F750\nG2 X-15 R15\nG2 X15 I15\nG0 Z10')
    end = axis(op='verify')
    assert not end['alarm'] and end['removed'] > 0
    for fraction in [0, .1, .7, 1, 0, 1]:
        assert axis.render(axis.ptr, 512, 320, helix['total']*fraction, 1., .4, 1., 32)
        state = axis.dll.cnc_data(axis.ptr)
        assert not state[22]
        if fraction in [0, 1]:
            assert abs(state[16] - end['removed'] * fraction) < .00001
    metrics['helix_removed'] = end['removed']
    result = verify('G0 A15 C25\nS8000 M3\nG1 Z-6 F200\nX15 A20 C40 F500\nG1 Z10\nG0 A0 C0')
    assert not result['alarm'] and result['removed'] > 100
    metrics['tilted_removed'] = result['removed']
    for line in ['G41', 'G90 G91', 'G2 X10 R1 F50', 'G43 H1', 'G1 X12', 'G1 X10 F8 X5',
                 'M99', 'T77 M6', 'G17 G3 X1 K0 F100', 'G0 X#1', 'G1 X1.2.3 F100']:
        try:
            job('G0 Z20\n' + line)
        except ValueError as exc:
            assert '第 2 行' in str(exc), exc
        else:
            raise AssertionError(line)
    assert abs(job('G1 X100 F600')['total'] - 10 - 10/650) < .001
    assert abs(job('G1 X10 F600\nG4 P2\nX20')['total'] - 4 - 20/650) < .001
    setup['tools'][0].update(flute=10, length=10)
    assert '刀柄' in verify('M3 S7000\nG1 Z-22 F400')['alarm']['reason']
    setup['tools'][0].update(flute=6, length=8)
    hit = verify('G0 X120\nG0 Z-31')['alarm']
    assert '转台支座' in hit['reason'] and hit['xyz'][2] > -31
    return metrics


def check_package(version='5.8.0', folder='axis58', summary='三向验收记录.json'):
    archive = Path('build')/f'AXIS-CNC-v{version}.zip'
    root = Path('build')/folder/'archive-check'
    with zipfile.ZipFile(archive) as z:
        assert z.testzip() is None
        for name in z.namelist():
            assert (root/name).resolve().is_relative_to(root.resolve())
            assert hashlib.sha256(z.read(name)).hexdigest() == digest(archive.parent/name)
        z.extractall(root)
    app = root/archive.stem
    data = json.loads((app/summary).read_bytes())
    assert data['engine'] == digest(app/'cnc_engine.dll')
    axis = Replay(app/'cnc_engine.dll')
    res = dict(sha=digest(archive), controls={}, frames=[])
    try:
        res['cuts'] = check_cuts(axis)
        print('Release FFI cutting and stops passed', flush=True)
        for path in sorted((app/'对照试件').rglob('*.axis')):
            axis(op='load', **json.loads(path.read_bytes()))
            v = axis(op='verify')
            assert not v['alarm']
            res['controls'][path.stem] = v['solid']['residual_mm3']
        assert [round(x, 2) for x in sorted(res['controls'].values())] == [0, 0, 22.32, 810.16, 1816, 7776]
        print(res['controls'], flush=True)
        for key, c in data['cases'].items():
            job = axis(op='workpiece', key=key)
            assert hashlib.sha256(base64.b64decode(axis(op='geometry')['stl'])).hexdigest() == c['step']['mesh']
            assert hashlib.sha256(job['code'].encode()).hexdigest() == c['code_hash']
        assert len(data['cases']) == 7
        print('7/7 in-package CAD and NC hashes verified', flush=True)
        job = axis(op='workpiece', key='yoke')
        for x, y, t in [(1280,720,0), (1920,1080,.45), (1024,704,.81), (1920,1440,.96), (1920,1080,1)]:
            start = time.perf_counter()
            assert axis.render(axis.ptr, x, y, t*job['total'], 1.09, .37, 1.38, 32)
            d = axis.dll.cnc_data(axis.ptr)
            assert not d[22]
            res['frames'].append([x, y, t, d[16], round(time.perf_counter()-start, 4)])
        assert res['frames'][0][3] == 0 and all(f[3] <= g[3] for f, g in zip(res['frames'], res['frames'][1:]))
        assert abs(d[16]-json.loads((Path('reports')/folder/'after/yoke.json').read_bytes())['base']['removed']) < .001
        timings = []
        for i in range(96):
            start = time.perf_counter()
            assert axis.render(axis.ptr, 1920, 1080, job['total'], 1.09+i*.01, .37, 1.38, 32)
            timings.append(1000*(time.perf_counter()-start))
        res['gpu_orbit_1080p_ms'] = dict(frames=96, median=statistics.median(timings), p95=sorted(timings)[91])
        print(res['gpu_orbit_1080p_ms'])
        json_save(Path('reports')/folder/'package-check.json', res)
    finally:
        axis.close()


if __name__ == '__main__':
    check_package()
