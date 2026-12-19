"""Render and check material changes and workholding with the packaged Windows DLL."""
import argparse
import base64
import ctypes as ct
import json
import math
from pathlib import Path

from verify_workpieces import DLL, OUT, Replay, digest, json_save, png


def frame(a, time, flags, path=None, zoom=1.0, angle=.51, pitch=.86):
    w,h=896,576
    pixels=a.render(a.ptr,w,h,time,angle,pitch,zoom,flags)
    assert pixels
    if path:
        png(path,w,h,ct.string_at(pixels,w*h*4))
    return a.dll.cnc_data(a.ptr)[:32]


def check(a, out):
    out.mkdir(exist_ok=True, parents=True)
    job=a(op='example',id=21)
    t=job['total']*.37
    fixed=frame(a,t,4,out/'cut.png')
    # Keep the reader on the exact same cutting segment, including a partial sweep.
    assert fixed[16]>0 and fixed[18]>0 and not fixed[22]
    held=[0,1,2,3,4,10,11,12,13,14,15,16,17,18,22,23]
    cases=[]
    for preset in job['materials']+[dict(id='custom',density=6.25,kc=1234)]:
        key=preset['id']
        r=a(op='material',material=key,density=preset['density'],kc=preset['kc'])
        fresh=frame(a,t,32,out/(key+'.png'),1.13)
        assert all(fresh[i]==fixed[i] for i in held)
        assert fresh[21]==0  # changing alloy must not re-mesh stock tiles
        m=r['material']
        assert m['id']==key and m['kc']==preset['kc'] and m['density']==preset['density']
        assert math.isclose(fresh[24],fresh[18]*m['kc']/60000,rel_tol=1e-6)
        assert math.isclose(m['remaining_g'],(fresh[17]-fresh[16])*m['density']/1000,rel_tol=1e-6)
        assert math.isclose(m['initial_g'],m['remaining_g']+m['chips_g'],rel_tol=1e-8)
        cases.append({**m,'instant_kw':fresh[24],'frame_sha256':digest(out/(key+'.png'))})
        again=frame(a,t,1<<20)
        assert all(again[i]==fixed[i] for i in held)
    assert len(cases)==8 and len({r['frame_sha256'] for r in cases})==8
    for bad in [dict(material='unknown'),dict(material='custom',density=0,kc=999)]:
        try:
            a(op='material',**bad)
        except ValueError:
            pass
        else:
            raise AssertionError(bad)
        same=frame(a,t,32)
        assert same[24]==cases[-1]['instant_kw'] and same[16]==fixed[16]
    inspect=a(op='verify')
    assert inspect['material']['id']=='custom' and not inspect['alarm']
    for c in cases:
        a(op='material',material=c['id'],density=c['density'],kc=c['kc'])
        report=a(op='verify')
        assert report['removed']==inspect['removed']
        for metric in ('peak_kw','peak_nm'):
            c[metric]=report['process'][metric]
            assert math.isclose(c[metric],inspect['process'][metric]*c['kc']/1234,rel_tol=1e-6)
    details=dict(seconds=fixed[10],line=int(fixed[11]),removed_mm3=fixed[16],
                 speed_cm3_min=fixed[18],initial_mm3=fixed[17],materials=cases)
    fixtures={}
    for name,cmd,f,count in [
            ('round',dict(op='example',id=21),'四爪夹持',4),
            ('bond',dict(op='workpiece',key='gear'),'粘接底板',6),
            ('rails',dict(op='workpiece',key='plate'),'对夹与平行垫铁',2)]:
        j=a(**cmd)
        v=a(op='verify')
        support=v['support']
        assert v['alarm'] is None and support['loose']==0
        assert support['fixture']==f and support['fasteners']==count
        if support['bonded']:
            assert support['seated_mm2']>0
        else:
            assert support['jaw_contacts']==support['jaws']
        b=frame(a,v['time'],1<<20,out/(name+'.png'),1,.39,.8)
        measured=a(op='seating',time=v['time'])
        assert measured==support
        z=frame(a,v['time'],(1<<20)|(1<<21),out/(name+'-contact.png'),1,.39,.8)
        assert z[16]==b[16] and digest(out/(name+'-contact.png'))!=digest(out/(name+'.png'))
        q=frame(a,v['time'],36,out/(name+'-mounted.png'),1,.39,.8)
        assert b[16]==q[16]==v['removed']
        fixtures[name]=support
        if name=='bond':
            blank=a(op='seating',time=0)
            assert blank['seated_mm2']>support['seated_mm2']>0
            assert frame(a,0,1<<20|1<<21,out/'bond-contact-blank.png',1,.39,.8)[16]==0
            fixtures['bond_blank']=blank
    # Save/reopen the plate with both its STEP target and its sampled preform.
    geom=a(op='geometry')
    mod=a(op='material',material='brass')
    assert geom['blank'] and geom['stl']
    back=a(op='load',geometry=geom,setup=mod['setup'],code=j['code'])
    assert back['setup']==mod['setup'] and back['model']==j['model'] and back['custom']
    raw=a(op='verify')
    assert raw['material']['id']=='brass' and v['removed']==raw['removed'] and v['solid']==raw['solid']
    frame(a,raw['time'],32,out/'brass-plate.png')
    # Same toolpath over the same preform, with the risers removed. A through
    # cut can now strike the protected table plane. Preserve this negative case.
    changed=a(op='load',retain=True,keep_target=True,code=j['code'],
              setup=dict(back['setup'],parallels=False))
    assert changed['custom'] and a(op='geometry')==geom
    assert frame(a,0,1<<20,out/'jaws.png')[16]==0
    v2=a(op='verify')
    assert v2['support']['fixture']=='双侧对夹' and v2['alarm']
    details.update(fixtures=fixtures,remounted=v2['support'],alarm=v2['alarm'],
                   roundtrip=dict(material=raw['material'],removed_mm3=raw['removed']))
    return details


def publish(folder):
    data=json.loads((folder/'checks.json').read_bytes())
    data['images']={p.stem:'data:image/png;base64,'+base64.b64encode(p.read_bytes()).decode('ascii')
                    for p in folder.glob('*.png')}
    template=Path(__file__).with_name('materials_report.html').read_text(encoding='utf8')
    (folder/'index.html').write_text(template.replace('__DATA__',json.dumps(data,ensure_ascii=False)),
                                     encoding='utf8')


if __name__=='__main__':
    ap=argparse.ArgumentParser()
    ap.add_argument('--dll',type=Path,default=DLL)
    ap.add_argument('--out',type=Path,default=OUT/'materials')
    args=ap.parse_args()
    axis=Replay(args.dll)
    try:
        results=check(axis,args.out)
    finally:
        axis.close()
    results['engine_sha256']=digest(args.dll)
    json_save(args.out/'checks.json',results)
    publish(args.out)
    print('finishes',len(results['materials']),'removed',results['removed_mm3'],'remount',results['alarm'])

