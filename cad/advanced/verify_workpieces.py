"""Replay every built-in CAD program with a shipping AXIS DLL, no UI interaction.

H:/software/freecad/bin/python.exe -B cad/advanced/verify_workpieces.py
Requires NumPy. Output is for offline validation. Does not control any hardware.
"""
import argparse
import base64
import ctypes as ct
from datetime import datetime
import hashlib
import json
import math
from pathlib import Path
import struct
import tempfile
import zipfile
import zlib

import numpy as np

from check_axis import Axis, HERE, MODELS, DESIGNS

ROOT = HERE.parents[1]
DLL = ROOT / 'build/AXIS-CNC-v5.4.0/cnc_engine.dll'
OUT = ROOT / 'reports/workpieces-5.4'
CAMERA = {
    'gear': (.37, .72), 'barrel': (.53, .43), 'impeller': (.43, .69),
    'yoke': (.98, .54), 'plate': (.39, .84), 'rocker': (.32, .78),
}
PROBES = {
    'impeller': [('中心孔',0,0),('叶片间流道',35,0),('出口流道',58,8),('盘缘',71,0)],
    'gear': [('轴孔',0,0),('扇窗',41,0),('腹板',27,0),('齿顶',68,0),('齿槽',67.71,6.27)],
    'yoke': [('两耳之间',0,0),('耳座横孔',41,0),('安装孔',60,37),('底板',60,0)],
    'plate': [('流道',0,6),('隔筋',0,0),('密封槽',0,39),('进出口',-56,-30),('沉台',70,16)],
    'barrel': [('轴孔',0,0),('闭合凸轮槽',45,0),('顶面环槽',32,0),('安装法兰',53,7)],
    'rocker': [('大轴孔',-55.5,-30),('小轴孔',62.5,-30),('第三轴孔',-19.5,35),('下减重窗',0,-34),('外廓',60,32)],
}


def json_save(path, obj):
    path.write_text(json.dumps(obj, ensure_ascii=False, indent=2, allow_nan=False)+'\n', encoding='utf8')


def digest(path):
    with path.open('rb') as f:
        return hashlib.file_digest(f,'sha256').hexdigest()


def png(path, w, h, rgba):
    # Serialize unmodified GPU color rows, excluding the separate tool camera.
    def chunk(tag, raw):
        return struct.pack('>I',len(raw))+tag+raw+struct.pack('>I',zlib.crc32(tag+raw))
    pixels=b''.join(b'\0'+rgba[k:k+w*4] for k in range(0,w*h*4,w*4))
    header=struct.pack('>2I5B',w,h,8,6,0,0,0)
    path.write_bytes(b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',header)+
                     chunk(b'IDAT',zlib.compress(pixels,5))+chunk(b'IEND',b''))


class Replay(Axis):
    def __init__(self,dll):
        super().__init__(dll)
        self.render=self.dll.cnc_frame
        self.render.argtypes=[ct.c_void_p,ct.c_uint32,ct.c_uint32,ct.c_double,
                              ct.c_float,ct.c_float,ct.c_float,ct.c_uint32]
        self.render.restype=ct.c_void_p
        self.dll.cnc_data.argtypes=[ct.c_void_p]
        self.dll.cnc_data.restype=ct.POINTER(ct.c_double)

    def shot(self,key,t,path=None,design=False):
        w,h=960,660
        yaw,pitch=CAMERA[key]
        addr=self.render(self.ptr,w,h,t,yaw,pitch,1.07,(1<<19) if design else 32)
        if not addr:
            raise RuntimeError('GPU frame missing')
        if path is not None:
            png(path,w,h,ct.string_at(addr,w*h*4))
        d=self.dll.cnc_data(self.ptr)
        return dict(seconds=d[10],line=int(d[11]),tool_index=int(d[12]),
                    removed_mm3=d[16],initial_mm3=d[17],alarm=bool(d[22]),segment=int(d[23]))


def capture(axis,key,folder,residual):
    folder.mkdir(exist_ok=True,parents=True)
    job=axis(op='workpiece',key=key)
    assert job['part']['key']==key and job['design'] and job['segments']>0
    geom=axis(op='geometry')
    cad=MODELS/key/(key+'.stl')
    assert base64.b64decode(geom['stl'])==cad.read_bytes()
    assert job['ended']
    dur=job['total']
    axis.shot(key,0,folder/'target.png',True)
    snapshots=[]
    for portion in (0,.25,.5,.75,1):
        name={0:'blank',.5:'half',1:'result'}.get(portion)
        snapshots.append(axis.shot(key,dur*portion,folder/(name+'.png') if name else None))
    final=axis(op='verify')
    assert snapshots[0]['removed_mm3']==0
    assert all(a['removed_mm3']<=b['removed_mm3']+1e-5 for a,b in zip(snapshots,snapshots[1:]))
    assert abs(final['removed']-snapshots[-1]['removed_mm3'])<.0001
    assert final['alarm'] or abs(final['time']-dur)<1e-6
    axis(op='export',time=dur,path=str(residual.resolve()))
    probes=[]
    for title,x,y in PROBES[key]:
        point=axis(op='probe',x=x,y=y,time=dur)
        probes.append({k:point.get(k) for k in ['xy','z','grid_z','target','line','intervals']} | {'title':title})
    replay=axis(op='load',code=job['code'],setup=job['setup'],geometry=geom)
    assert replay['model']==job['model'] and replay['segments']==job['segments']
    again=axis(op='verify')
    unchanged=all(again[f]==final[f] for f in ('time','alarm','profile','deviation','support','solid','material')) and abs(again['removed']-final['removed'])<1e-5
    if not unchanged:
        raise ValueError('Project replay differs from timed run: '+key)
    # Re-run at a finer resolution. Never interpolate an existing stock or target.
    if job['custom']:
        setup=dict(job['setup'],pitch=.11)
        axis(op='blank',setup=setup,path=str(MODELS/key/'preform.stl'),code='G0 Z10\nM30')
        run2=axis(op='reference',setup=setup,code=job['code'],path=str(cad),retain=True)
        assert run2['custom']
        v=axis(op='verify')
        fine=dict(fine=setup['pitch'],volume=v['removed'],alarm=v['alarm'],time=v['time'],
                  profile=v['profile'] | dict(over=abs(v['deviation'][0]),left=v['deviation'][1]),solid=v['solid'],
                  support=v['support'],peak_load=v['process']['ratio'],nodes=run2['cols']*run2['rows'])
    else:
        fine=axis(op='refine')
    for v in (final,fine):
        assert v['alarm'] is None and v['support']['bodies']==1 and v['support']['loose']==0,(key,v['alarm'],v['support'])
        assert v['solid']['available'] and v['solid']['coverage_pct']>93,(key,v['solid'].get('reason'))
        v['solid'].pop('map',None)
    out=dict(key=key,title=job['part']['title'],operation=job['part']['operation'],flip=job.get('flip'),
             setup=job['setup'],custom=job['custom'],duration=dur,segments=job['segments'],
             cols=job['cols'],rows=job['rows'],moves_mm=job['length'],stl_sha256=digest(cad),
             code_sha256=hashlib.sha256(job['code'].encode('utf8')).hexdigest(),
             stock_sha256=digest(residual),step_sha256=digest(cad.with_suffix('.step')),
             replay_consistent=unchanged,frames=snapshots,
             verify={k:final[k] for k in ('alarm','time','removed','profile','deviation','support','over_at','left_at','solid','material')},
             peak_kw=final['process']['peak_kw'],peak_nm=final['process']['peak_nm'],
             peak_load=final['process']['ratio'],finer=fine,probes=probes)
    (folder/'program.txt').write_bytes(job['code'].encode('utf8'))
    json_save(folder/'run.json',out)
    print(key,'segments',job['segments'],'removed',round(final['removed'],3),'alarm',final['alarm'],
          'out_of_spec',final['profile']['high'],final['profile']['deep'],
          'fine',fine['fine'],fine['profile']['high'],fine['profile']['deep'],flush=True)
    return out


def run_batch(axis,args):
    out=args.out
    out.mkdir(exist_ok=True,parents=True)
    meta=dict(ran=datetime.now().astimezone().isoformat(timespec='seconds'),
              library=args.dll.name, sha256=digest(args.dll), parts=list(DESIGNS))
    json_save(out/'engine.json',meta)
    with zipfile.ZipFile(out/'stock-stl.zip','w',zipfile.ZIP_DEFLATED,compresslevel=2) as pack:
        for key in DESIGNS:
            residual=args.raw/(key+'-stock.stl')
            capture(axis,key,out/key,residual)
            pack.write(residual,residual.name)
    results=axis(op='suite')
    json_save(out/'regression.json',results)
    print('other regression cases',sum(c['ok'] for c in results['cases']),len(results['cases']),flush=True)


def plate_study(axis,args):
    part='plate'
    job=axis(op='workpiece',key=part)
    rows=[]
    for pitch in (.125,.12,.115,.11,.107):
        setup=dict(job['setup'],pitch=pitch)
        axis(op='blank',setup=setup,path=str(MODELS/part/'preform.stl'),code='G0 Z10\nM30')
        trial=axis(op='reference',setup=setup,path=str(MODELS/part/'plate.stl'),code=job['code'],retain=True)
        check=axis(op='verify')
        record={k:check[k] for k in ('profile','deviation','removed','over_at','left_at','alarm','solid')}
        record['solid'].pop('map',None)
        record.update(pitch=pitch,cols=trial['cols'],rows=trial['rows'])
        if pitch==.11:
            axis(op='export',time=trial['total'],path=str(args.raw/'plate-fine.stl'))
            (args.raw/'plate-fine.heights').write_bytes(base64.b64decode(axis(op='geometry')['surface']))
        print('plate',pitch,trial['cols'],trial['rows'],record['profile']['deep'],record['profile']['high'],
              record['deviation'],record['over_at'],record['left_at'],flush=True)
        rows.append(record)
    json_save(args.out/'plate'/'sensitivity.json',rows)


def stl(path):
    # AXIS stock export and the bundled targets are binary STL, in mm.
    with path.open('rb') as fp:
        fp.seek(80)
        count=struct.unpack('<I',fp.read(4))[0]
    dtype=np.dtype([('normal','<f4',(3,)),('p','<f4',(3,3)),('tag','<u2')])
    assert path.stat().st_size==84+50*count
    return np.memmap(path,dtype=dtype,mode='r',offset=84,shape=(count,))


def layers(ids,z,size):
    if not len(ids):
        raise ValueError('No intersections')
    order=np.lexsort((z,ids))
    ids=ids[order]
    z=z[order]
    distinct=np.r_[True,(np.diff(ids)!=0)|(np.diff(z)>1e-8)]
    ids,z=ids[distinct],z[distinct]
    counts=np.bincount(ids,minlength=size)
    if np.any(counts%2):
        raise ValueError(f'Unpaired ray hits: {np.count_nonzero(counts%2)}')
    columns=np.zeros((size,int(counts.max())),dtype=np.float64)
    ranks=np.arange(len(ids))-(np.cumsum(counts)-counts)[ids]
    columns[ids,ranks]=z
    return columns.reshape(size,-1,2)


def stock_layers(path,nx,ny,w,h):
    # Each horizontal rectangle is written as two triangles. The first one
    # begins at the lower-left XY corner and has exactly one grid step per side.
    mesh=stl(path)
    faces=mesh[np.abs(mesh['normal'][:,2])>.99]
    assert len(faces)%2==0
    t=faces['p'][::2].astype('f8')
    assert np.all(t[:,0,2]==faces['p'][1::2,0,2])
    assert np.all(np.abs(np.ptp(t[:,:,:2],axis=1)-[w/nx,h/ny])<.00004)
    i=np.rint((t[:,0,0]+w/2)*nx/w).astype('i8')
    j=np.rint((t[:,0,1]+h/2)*ny/h).astype('i8')
    assert (i>=0).all() and (j>=0).all() and (i<nx).all() and (j<ny).all()
    return layers(i+j*nx,t[:,0,2],nx*ny)


def target_layers(path,nx,ny,w,h):
    # Independent ray / triangle intersections. Retain every material interval
    # (including the material both above and below a through-side bore).
    tri=stl(path)['p'].astype('f8')
    lo,hi=tri.min(axis=(0,1)),tri.max(axis=(0,1))
    tri-=np.array([(lo[0]+hi[0])/2,(lo[1]+hi[1])/2,hi[2]])
    # Avoid exact shared vertices. Perturb well below both the sampling pitch
    # and STL chordal tolerance. No sample is moved to correct a mismatch.
    tri[:,:,:2]=(tri[:,:,:2]+[w/2-1.793e-6,h/2-2.371e-6])*[nx/w,ny/h]-.5
    a=tri[:,0]
    v=tri[:,1]-a
    u=tri[:,2]-a
    det=v[:,0]*u[:,1]-v[:,1]*u[:,0]
    start=np.maximum(np.ceil(tri[:,:,:2].min(axis=1)).astype('i8'),0)
    stop=np.minimum(np.floor(tri[:,:,:2].max(axis=1)).astype('i8')+1,[nx,ny])
    extent=np.maximum(stop-start,0)
    area=extent[:,0]*extent[:,1]
    good=np.flatnonzero((area>0)&(np.abs(det)>1e-12))
    end=np.cumsum(area[good])
    ids,z=[],[]
    k=0
    while k<len(good):
        b=max(k+1,int(np.searchsorted(end,end[k]+320000)))
        cells=good[k:b]
        n=area[cells]
        idx=np.repeat(cells,n)
        flat=np.arange(n.sum())-np.repeat(np.cumsum(n)-n,n)
        x=start[idx,0]+flat%extent[idx,0]
        y=start[idx,1]+flat//extent[idx,0]
        dx=x-a[idx,0]
        dy=y-a[idx,1]
        s=(dx*u[idx,1]-dy*u[idx,0])/det[idx]
        t=(v[idx,0]*dy-v[idx,1]*dx)/det[idx]
        ok=(s>=-1e-12)&(t>=-1e-12)&(s+t<=1+1e-12)
        ids.append((y*nx+x)[ok])
        z.append((a[idx,2]+s*v[idx,2]+t*u[idx,2])[ok])
        k=b
    return layers(np.concatenate(ids),np.concatenate(z),nx*ny)


def thickness(rays):
    return np.sum(rays[:,:,1]-rays[:,:,0],axis=1)


def top(rays,floor):
    return np.max(np.where(rays[:,:,1]>rays[:,:,0],rays[:,:,1],floor),axis=1)


def compare(key,args):
    folder=args.out/key
    result=json.loads((folder/'run.json').read_text(encoding='utf8'))
    setup=result['setup']
    nx,ny=result['cols'],result['rows']
    w,h=setup['width'],setup['depth']
    area=w*h/nx/ny
    src=MODELS/key
    target=target_layers(src/(key+'.stl'),nx,ny,w,h)
    stock=stock_layers(args.raw/(key+'-stock.stl'),nx,ny,w,h)
    start=result['frames'][0]['initial_mm3']
    removed=result['verify']['removed']
    length=thickness(stock)
    lengths=thickness(target)
    actual=length.sum()*area
    wanted=lengths.sum()*area
    assert abs(actual+removed-start)<.1,(actual,removed,start)
    common=np.zeros(nx*ny)
    for a in range(stock.shape[1]):
        for b in range(target.shape[1]):
            common+=np.maximum(0,np.minimum(stock[:,a,1],target[:,b,1])-np.maximum(stock[:,a,0],target[:,b,0]))
    extra=np.maximum(0,length-common)
    missing=np.maximum(0,lengths-common)
    step=json.loads((src/'check.json').read_text(encoding='utf8'))['volume_mm3']
    # Use the integrated CAD volume as a reference, not the height of the top.
    assert abs(wanted-step)/step<.003,(key,wanted,step)
    rec=dict(initial_mm3=start,stock_mm3=actual,target_step_mm3=step,
             target_grid_mm3=wanted,target_grid_error_pct=100*(wanted-step)/step,
             correct_removal_pct=100*(removed-area*missing.sum())/(removed-area*missing.sum()+area*extra.sum()),
             residual_mm3=area*extra.sum(),missing_mm3=area*missing.sum(),
             full_depth_extra_columns=int(np.count_nonzero(extra>setup['tolerance']['left_mm'])),
             full_depth_missing_columns=int(np.count_nonzero(missing>setup['tolerance']['over_mm'])),
             max_material_layers=int(target.shape[1]),stock_max_layers=int(stock.shape[1]))
    def intervals(r,i):
        return [[round(float(l),5),round(float(u),5)] for l,u in r[i] if u>l]
    for p in result['probes']:
        x,y=p['xy']
        i=int((x+w/2)*nx/w)+int((y+h/2)*ny/h)*nx
        p.update(model_z=intervals(target,i),actual_z=intervals(stock,i),
                 extra_wall=round(float(extra[i]),5),lost_wall=round(float(missing[i]),5))
    native=result['verify']['solid']
    rec['engine_delta_mm3']={k:native[k]-rec[k] for k in ('residual_mm3','missing_mm3','stock_mm3')}
    # Independent reader uses original f64 positions, FFI uses f32 in G54.
    assert abs(rec['engine_delta_mm3']['stock_mm3'])<.1
    assert abs(native['coverage_pct']-rec['correct_removal_pct'])<.05,(key,rec,native)
    result['volume_check']=rec
    json_save(folder/'run.json',result)
    print(key,'volume%% %.3f, extra %.3f mm3, missing %.3f mm3, layers %d'%
          (rec['correct_removal_pct'],rec['residual_mm3'],rec['missing_mm3'],target.shape[1]),flush=True)
    # For the offline viewer. 1 sample = 0.01 mm, including behind the topmost surface.
    fields=np.stack((lengths,length,extra,missing),axis=-1).reshape(ny,nx,4)
    buf=np.rint(fields[::-1]*100).astype('<u2').tobytes()
    (folder/'layers.bin').write_bytes(zlib.compress(buf,9))
    return result


def plate_edges(args):
    # Locate every discrepancy in the 0.11 mm run against the analytic edges
    # in finish.py. This is a diagnostic. Never discard any samples.
    nx,ny=1455,1000
    layers0=stock_layers(args.raw/'plate-fine.stl',nx,ny,160,110)
    ref=np.fromfile(args.raw/'plate-fine.heights',dtype='<f4')
    actual=top(layers0,-18)
    problem=np.flatnonzero(actual-ref<-.02)
    study=json.loads((args.out/'plate'/'sensitivity.json').read_text(encoding='utf8'))
    expected=next(r for r in study if r['pitch']==.11)
    assert len(problem)==expected['profile']['deep']
    from build import plate_bolts
    points=[]
    for i in problem:
        x=(i%nx+.5)*160/nx-80
        y=(i//nx+.5)*110/ny-55
        edges=[(abs(abs(x)-64),'密封槽内直边')] if abs(y)<=30 else []
        for cx,cy in plate_bolts():
            edges.append((abs(math.hypot(x-cx,y-cy)-4.8),'沉台外缘'))
        for cy in (-30,30):
            edges.append((abs(math.hypot(x+56,y-cy)-3.5),'通口孔缘'))
        for j in range(5):
            cx=52 if j%2==0 else -52
            if (x-cx)*cx>=0:
                edges.append((abs(math.hypot(x-cx,y+24-12*j)-2),'回弯内缘'))
        delta,which=min(edges)
        points.append(dict(x=float(x),y=float(y),actual=float(actual[i]),model=float(ref[i]),
                           nearest=which,boundary_gap_mm=delta))
    from collections import Counter
    summary=dict(feature_counts=dict(Counter(p['nearest'] for p in points)),
                 max_xy_mm=max((p['boundary_gap_mm'] for p in points),default=0),
                 points=points)
    json_save(args.out/'plate'/'edge-probes.json',summary)
    print('plate edges',summary['feature_counts'],'max distance',summary['max_xy_mm'],flush=True)
    return summary


def feature_check(axis,args):
    # Probe each repeated feature at its design station against the replayed stock.
    tests={
        'impeller': [('出口周向测点',[(68*math.cos(math.tau*k/18),68*math.sin(math.tau*k/18)) for k in range(18)])],
        'gear':[('齿槽',[(68*math.cos(math.tau*(k+.5)/34),68*math.sin(math.tau*(k+.5)/34)) for k in range(34)]),
                ('扇窗',[(41*math.cos(math.tau*k/8),41*math.sin(math.tau*k/8)) for k in range(8)])],
        'yoke':[('底脚孔',[(x,y) for x in (-60,60) for y in (-37,37)]),('横孔中心列',[(-41,0),(41,0)])],
        'plate':[('流道',[(0,i) for i in range(-30,31,12)]),('进出口',[(-56,30),(-56,-30)])],
        'barrel':[('凸轮槽所在圆柱',[(45*math.cos(math.tau*k/24),45*math.sin(math.tau*k/24)) for k in range(24)])],
        'rocker':[('三支点轴孔',[(-55.5,-30),(62.5,-30),(-19.5,35)])],
    }
    for part,groups in tests.items():
        job=axis(op='workpiece',key=part)
        result={}
        for title,points in groups:
            values=[]
            for x,y in points:
                p=axis(op='probe',x=x,y=y,time=job['total'])
                values.append({k:p.get(k) for k in ('xy','grid_z','target','intervals','target_ranges','line')})
            result[title]=values
        json_save(args.out/part/'features.json',result)
        print(part,[(label,len(v),sum(not p['intervals'] for p in v),sum(p['line']==0 for p in v)) for label,v in result.items()],flush=True)


def publish(args):
    import csv
    data=dict(meta=json.loads((args.out/'engine.json').read_text(encoding='utf8')),
              study=json.loads((args.out/'plate'/'sensitivity.json').read_text(encoding='utf8')),parts=[])
    rail=args.out/'rail'
    if (rail/'validation.json').is_file():
        record=json.loads((rail/'validation.json').read_bytes())
        if record['engine_sha256']==data['meta']['sha256']:
            data['rail']=record
            for k in ('both','no_back'):
                record[k]['bottom']=base64.b64encode((rail/(k+'-bottom.png')).read_bytes()).decode('ascii')
    csv_rows=[['零件','程序时长_s','运动段','模拟报警','复算一致','网格_mm','网格列数','初始体积_mm3','已去除_mm3',
               '多余材料_mm3','缺失材料_mm3','正确去料占比_pct','上表面欠切点','上表面过切点','细网格_mm',
               '细网格上表面欠切点','细网格上表面过切点','三维余量超差列','三维缺料超差列','加密三维余量超差列','加密三维缺料超差列','加密去料覆盖率_pct','观察']]
    with zipfile.ZipFile(args.out/'stock-stl.zip') as z:
        for key in DESIGNS:
            folder=args.out/key
            part=json.loads((folder/'run.json').read_text(encoding='utf8'))
            assert hashlib.sha256(z.read(key+'-stock.stl')).hexdigest()==part['stock_sha256']
            c=part['volume_check']
            v,fine=part['verify'],part['finer']
            done=v['removed']-c['missing_mm3']
            pct=100*done/(done+c['residual_mm3'])
            current,refined=v['solid'],fine['solid']
            note='三维余量超差 {:,} 列，缺料超差 {:,} 列。'.format(current['high'],current['deep'])
            if current['passed']:
                note='默认网格达标。' + ('加密网格出现超差。' if not refined['passed'] else '加密网格达标。')
            features=json.loads((folder/'features.json').read_bytes())
            summaries=[]
            for label,items in features.items():
                hit=sum(bool(q['line']) for q in items)
                through=sum(not q['intervals'] for q in items)
                summaries.append(f'{label}共 {len(items)} 点，刀路经过 {hit} 点，贯通 {through} 点')
            explain='。'.join(summaries)+'。'
            base=ROOT/'reports/workpieces-5.2'/key/'run.json'
            part['before']=json.loads(base.read_bytes())['volume_check']['correct_removal_pct'] if base.is_file() else None
            images={k:base64.b64encode((folder/(k+'.png')).read_bytes()).decode('ascii')
                    for k in ['blank','half','result','target']}
            part.update(correct_pct=pct,note=note,explain=explain,images=images,
                        layers=base64.b64encode((folder/'layers.bin').read_bytes()).decode('ascii'))
            data['parts'].append(part)
            csv_rows.append([part['title'],round(part['duration'],3),part['segments'],v['alarm'] or '无',
                             part['replay_consistent'],part['setup']['pitch'],v['profile']['points'],
                             round(c['initial_mm3'],5),round(v['removed'],5),round(c['residual_mm3'],5),
                             round(c['missing_mm3'],6),round(pct,4),v['profile']['high'],v['profile']['deep'],
                             round(fine['fine'],5),fine['profile']['high'],fine['profile']['deep'],current['high'],current['deep'],refined['high'],refined['deep'],round(refined['coverage_pct'],4),note])
            print(part['title'],'%.4f'%pct,flush=True)
    with (args.out/'measurements.csv').open('w',encoding='utf-8-sig',newline='') as fp:
        csv.writer(fp).writerows(csv_rows)
    template=(HERE/'workpieces_report.html').read_text(encoding='utf8')
    (args.out/'index.html').write_text(template.replace('__REPORT__',json.dumps(
        data,ensure_ascii=False,separators=(',',':'),allow_nan=False)),encoding='utf8')


def main():
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument('--dll',type=Path,default=DLL)
    ap.add_argument('--out',type=Path,default=OUT)
    ap.add_argument('--publish-only',action='store_true',help='regenerate HTML and CSV from existing runs')
    args=ap.parse_args()
    if not args.publish_only:
        with tempfile.TemporaryDirectory(prefix='axis-workpieces-') as temp:
            args.raw=Path(temp)
            engine=Replay(args.dll)
            try:
                run_batch(engine,args)
                feature_check(engine,args)
                plate_study(engine,args)
            finally:
                engine.close()
            plate_edges(args)
            for key in DESIGNS:
                compare(key,args)
    publish(args)


if __name__=='__main__':
    main()

