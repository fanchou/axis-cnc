"""Build and replay the Windows release. Shared ZIP and inspection checks with 5.15."""
import FreeCAD
from pathlib import Path
import sys
import package_axis515 as archive
from verify_axis516 import DLL,OUT,PREV,PROJECTS,read,CHANGED,digest

NOTES={
    'rocker':'复测三个凸台的斜面、壁根、上沿和背面孔口。局部法向复测通过，坐标方向仍有余量超差列。',
    'gear':'双面清键槽角，精修腹板锥肩、渐开线和扇窗。键槽内角仍有两点超差，圆柱刀具会留下圆角。',
    'barrel':'先贯通键槽，再从不同半径沿闭槽两侧精修。请核对键槽内角与侧壁过渡。',
    'yoke':'精修耳座圆顶、筋板斜面及根部。独立 STEP 测点本次均通过，网格法向仍有超差和未解析点。',
    'impeller':'叶间增加两轮各六个方向的球刀补切，九个扇区沿轮毂连续变角精修。流道和叶根仍需检查。',
}


def comparison(q,r):
    prev=read(PREV/(q['key']+'.json'))
    assert prev['hash']==r['source']['code']
    assert q['before']==prev['report']['solid']['residual_mm3']
    changed=q['key'] in CHANGED
    if changed or q['key'] in archive.EXTRA:
        for ending in (['','-prior'] if changed else ['']):
            file=OUT/(q['key']+ending+'.png')
            view=read(file.with_suffix('.view.json'))
            assert view['source']==(prev['hash'] if ending else q['nc'])
            assert view['engine']==r['engine'] and view['file']==digest(file)
            if not ending:q['camera']=view['pose']
            assert view['pose']==q['camera']
    old=prev['step']
    if q['key'] in ('gear','barrel','impeller'):
        evidence=read(OUT/'keyways.json')
        slot=evidence['cases'][q['key']]
        assert evidence['engine']==r['engine'] and slot['program']==q['nc']
        assert slot['step']==r['step']['step'] and slot['max_error']<.0001
        q['slot']=slot
    fine=prev['report']['refine']['solid']['residual_mm3']
    assert (q['after']<q['before'] and q['fine']<fine) if changed else (q['after']==q['before'] and q['fine']==fine)
    q.update(previous=dict(fine=fine,left=old['max_left'],high=old['high'],deep=old['deep'],
        unresolved=old['unresolved'],time=prev['total'],hash=prev['hash']),
        changed=changed,info=NOTES.get(q['key']),flex_tool=r['report']['process']['flex_tool'],
        limit_um=r['setup']['tolerance']['left_mm']*1000)


if __name__=='__main__':
    archive.DLL,archive.OUT,archive.PROJECTS,archive.APP=DLL,OUT,PROJECTS,DLL.parent
    archive.ENTRY=Path(__file__).resolve()
    archive.VERSION,archive.TAG='5.16.0','axis516'
    archive.extend_case=comparison
    if sys.argv[1:2]==['--replay']:archive.replay_archive(*map(Path,sys.argv[2:]))
    elif sys.argv[1:2]==['--report']:archive.summary()
    else:archive.pack()
