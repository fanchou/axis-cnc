"""Assemble GUI, replayable controls and the standalone 5.7 report."""
from pathlib import Path
import hashlib
import json
import shutil
import zipfile

from report_precision import ROOT, OUT, main as make_report, sha

APP = ROOT / 'build/AXIS-CNC-v5.7.0'
GUIDE = """AXIS 5.7.0   |   Windows x64   |   离线数控铣削仿真

第一次使用
完整解压，保留 data、exe、dll 的相对位置，再运行 cnc.exe。点「零件库」选择双耳回转支座或闭槽圆柱凸轮。也可用 cnc.exe --parts 直接进入零件库，或用 cnc.exe --rose 查看整块黄铜玫瑰。应用没有实机控制接口。

观察加工
「CAD 目标」显示设计外形。「播放去料」从毛坯开始切削。「全程校验」运行至末尾或第一次报警。支座和凸轮先加工端面，再用 V5-290L 的 90° 摆角加工侧面。可拖动时间轴查看靠近末尾的工序。进入「工位」后切换「原始网格」可以对照显示曲面和真实采样列。保存菜单可导出当前余料 STL。

查看几何结果
「报告」内查看目标去料覆盖率、余量与缺料、遮挡区、法向抽检和装夹。点击最大偏差项定位。选择「加密复算」可在更细的网格上重放，复杂程序可能需要一分钟或更久。冷板与玫瑰通过两档网格的实体验收，其余五件仍有局部余量超差。冷板仍有部分法向点无法判定。
离线打开「七件加工对照.html」即可拖动分界线比较 5.6 和 5.7、设计与去料、逐列网格与曲面显示。逐件原始数值见「七件复核数据.json」。

试验刀径与装夹
在「打开 → 打开仿真工程」依次载入「对照试件」里的 .axis 文件，再点「全程校验」。双面窄槽只用 Ø6 粗刀时残料为 1,816 mm³，追加 Ø3 清根后默认和加密网格均为 0。双面导轨漏铣背面时顶面合格，三维验收会查出 7,776 mm³ 残料。
「材质与装夹」可切换材质、查看夹具和底面接触。改变材质会更新质量与切削负载估算，保留程序。更改装夹会回到原始毛坯。粘接底板在标准机型总抬高 6 mm，在全摆角机型总抬高 10 mm。底面接触颜色仅表示几何接触。

重新生成刀路
回放内置零件和 .axis 工程无需安装 FreeCAD。若需重新导入 STEP 或封闭 STL，请使用带 NumPy 和 Shapely 2 的 FreeCAD Python，必要时将 AXIS_FREECAD_PYTHON 设为该解释器的完整路径。
在「打开 → STEP / STL 实体分层 CAM」中选择双面窄槽 STEP。粗刀直径 6、层深 2、背面深度 3、仿真间距 0.125，清根刀直径分别设为 0 和 3，单位均为毫米。外部 CAM 支持固定刀轴和翻面。内置零件的专用侧铣、分度和回转刀路未推广到任意模型。

限制
结果按所选余量和缺料阈值进行网格与抽样检查。未判定点需复核。模型未标定实际机床、夹紧力、刀具挠曲、振动、磨损和热变形。未报警无法保证零碰撞。程序与结果仅供离线仿真，请勿直接下发实机或据此放行生产。
"""


def bundle():
    make_report()
    summary = json.loads((OUT / 'summary.json').read_bytes())
    engine = summary['after']
    assert engine == sha(APP / 'cnc_engine.dll') == sha(ROOT / 'native/target/release/cnc_engine.dll')
    assert sha(APP / 'data/flutter_assets/cad/advanced/solid_cam.py') == sha(Path(__file__).with_name('solid_cam.py'))
    (APP / '使用说明.txt').write_text(GUIDE, encoding='utf-8-sig')
    for source, name in {
        'index.html': '七件加工对照.html',
        'summary.json': '七件复核数据.json',
        'slots/slots.step': '对照试件/双面窄槽/双面窄槽.step',
        'slots/rough.axis': '对照试件/双面窄槽/01 仅用粗刀.axis',
        'slots/finish.axis': '对照试件/双面窄槽/02 增加清根.axis',
        'rail/guide.step': '对照试件/双面导轨/双面导轨.step',
        'rail/no_back.axis': '对照试件/双面导轨/01 漏铣背面.axis',
        'rail/both.axis': '对照试件/双面导轨/02 完整双面.axis',
    }.items():
        dest = APP / name
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(OUT / source, dest)
    archive = APP.parent / (APP.name + '.zip')
    files = sorted(p for p in APP.rglob('*') if p.is_file())
    with zipfile.ZipFile(archive, 'w', zipfile.ZIP_DEFLATED, compresslevel=5) as z:
        for p in files:
            z.write(p, p.relative_to(APP.parent))
    with zipfile.ZipFile(archive, 'r') as z:
        assert z.testzip() is None
        assert len(z.namelist()) == len(files)
        for p in files:
            assert hashlib.sha256(z.read(p.relative_to(APP.parent).as_posix())).hexdigest() == sha(p)
    print(archive, archive.stat().st_size, sha(archive), len(files), 'verified files')


if __name__ == '__main__':
    bundle()
