"""Bundle the verified Windows build with the recorded handoff and sample projects."""
from pathlib import Path
import json
import shutil
import zipfile

from verify_axis59 import ROOT, OUT, DLL, digest, json_save
from report_precision import PARTS
from check_axis58_package import check_package

APP=DLL.parent
HERE=Path(__file__).parent
GUIDE="""AXIS 5.9.0   |   Windows x64   |   离线数控铣削仿真

启动
完整解压后运行 cnc.exe，保留 data 和各动态库。默认启动的五轴槽盘先用 T1 换入 T2 球头铣刀。回放无需安装 FreeCAD，不连接机床。

观察换刀
在下方播放栏选择「换刀回放」，点击刀号组合可单独播放该次交接，返回后暂停。手动拖动局部进度条可以检查交接瞬间，点击分段色条可停在相应阶段。建议先看「零件库 → 双耳回转支座」，有六把刀、五次交接。用 cnc.exe --rose 可直接打开整块黄铜玫瑰。
连续播放到换刀时默认把高于 1× 的速度降至原速，完成后自动恢复。可在换刀列表里关闭。全程校验直接计算结果。程序的换刀行可以使用左侧程序列表定位。
「自动换刀复核.html」含原速与半速录像和七件结果，旁边的 ATC.mp4 可单独播放。逐次记录见「换刀与几何验收.json」。

换刀规则
刀具表第一把预装在主轴。T 选择刀号，M6 执行换刀，同刀号不重复交换。初始刀具和程序用刀合计最多八把，按首次使用顺序分配固定刀位。要求 A0、Z 至少 10 mm，换刀指令与运动分行。
主轴停转、关冷却、退刀、横移至刀库、定向、刀叉承接、松开、抬升、转位、装刀、锁紧、退出、按新刀长返回。松刀后仪表用主轴安装面坐标，装刀后恢复刀尖坐标。「加工设置」中的交接时间不含接近与返回，受升降速度、加速度和分度角约束。再次切削前按程序启动主轴和冷却。

几何复核
「全程校验 → 报告 → X / Y 侧向复算」查看三向网格。实时去料、支撑与导出 STL 使用 Z 向材料区间。七件里只有冷板通过三向及加密网格，另有 36 个 STEP 测点未判定。玫瑰两档 Z 向达标，侧向仍有局部超差。请分别检查曲面法向和各轴投影。

对照试件
「打开 → 打开仿真工程」载入对照试件目录的 .axis 工程，分别运行全程校验。双面窄槽比较 Ø6 粗刀和 Ø3 清根，导轨比较背面漏铣与完整加工，球面凹模比较分层开粗与追加球刀精修。重新导入 STEP 需要带 NumPy、Shapely 2 的 FreeCAD Python，必要时设置 AXIS_FREECAD_PYTHON。
刀库为本仿真机型的定制机构，夹紧与松开按理想约束交接，未模拟拉钉受力、弹性变形、传感器故障或实机 PLC。外部球刀精修仅针对正面可达区域。几何复算与抽检有分辨率限制。请勿将本程序或示例直接用于实机加工或安全放行。
"""

def read(p):
    return json.loads(p.read_bytes())

def build():
    engine=digest(DLL)
    assert engine==digest(ROOT/'native/target/release/cnc_engine.dll')
    assert digest(APP/'data/flutter_assets/cad/advanced/solid_cam.py')==digest(HERE/'solid_cam.py')
    movie=read(OUT/'movie.json')
    assert movie['engine']==engine and movie['sha']==digest(OUT/'ATC.mp4')
    cases={}
    for k in ['yoke','rose','impeller','gear','barrel','plate','rocker']:
        case=read(OUT/'after'/(k+'.json'))
        c=read(OUT/'cycles'/(k+'.json'))
        assert engine==c['engine']==case['sha']
        assert all(case['unchanged'].values()) and abs(c['removed']-case['base']['removed'])<.0001
        assert case['export']['sha256']==digest(OUT/'after'/(k+'.stl'))
        assert all(not case[a]['alarm'] for a in ('fine','base'))
        limits={a:case[a]['solid'] for a in ('base','fine')}
        limits.update({a:case['lateral'][a] for a in 'xy'})
        for row in limits.values():row.pop('map',None)
        step=case['cad_samples']
        step.pop('values')
        cases[k]=dict(name=PARTS[k][0],code_hash=case['code_hash'],step=step,
            grids=limits,export=case['export'],unchanged=case['unchanged'],**c)
    startup=read(OUT/'cycles/cam.json')
    assert engine==startup['engine']
    events=[e for c in cases.values() for e in c['changes']]
    assert len(events)==25 and all(e['rewind'] and e['removed_before']==e['removed_after'] for e in events)
    data=dict(engine=engine,cases=cases,opening=startup,movie=movie,events=len(events),
              samples=sum(c['samples'] for c in events),max_tcp_mm=max(c['tcp_return_mm'] for c in events),
              max_seat_mm=max(c['seat_offset_mm'] for c in events))
    json_save(OUT/'summary.json',data)
    html=(HERE/'exchange.html').read_text('utf8').replace('/*DATA*/',json.dumps(data,ensure_ascii=False,allow_nan=False))
    (OUT/'index.html').write_text(html,encoding='utf8')
    for src,dest in [('index.html','自动换刀复核.html'),('summary.json','换刀与几何验收.json'),('ATC.mp4','ATC.mp4')]:
        shutil.copyfile(OUT/src, APP/dest)
    shutil.copytree(ROOT/'build/AXIS-CNC-v5.8.0/对照试件',APP/'对照试件',dirs_exist_ok=True)
    (APP/'使用说明.txt').write_text(GUIDE,encoding='utf-8-sig')
    archive=APP.parent/(APP.name+'.zip')
    with zipfile.ZipFile(archive,'w',zipfile.ZIP_DEFLATED,compresslevel=5) as z:
        for p in sorted(APP.rglob('*')):
            if p.is_file() and 'log' not in p.relative_to(APP).parts:
                z.write(p,p.relative_to(APP.parent))
    print(archive,archive.stat().st_size,digest(archive),len(z.namelist()),'files',flush=True)
    check_package('5.9.0','axis59','换刀与几何验收.json')

if __name__=='__main__':
    build()
