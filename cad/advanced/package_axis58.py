"""Assemble GUI, replayable controls and the standalone 5.8 report."""
from pathlib import Path
import hashlib
import json
import shutil
import zipfile

from report_axis58 import ROOT, DEST as OUT, APP, build as make_report, sha

GUIDE = """AXIS 5.8.0   |   Windows x64   |   离线数控铣削仿真

开始使用
完整解压，保持 data、exe 和 dll 的相对路径，运行 cnc.exe。使用 cnc.exe --parts 可直接进入零件库，cnc.exe --rose 打开一体式黄铜玫瑰。回放内置模型与仿真工程不需要安装 FreeCAD。

连续五轴切削
在「零件库」选择「分流式扭叶叶轮」。选择「播放去料」观察刀具切削。最后约 4% 的程序时间包含 144 条 Ø2.7 球刀精修路径，A、C 随叶片扭转改变。拖动时间轴可跳到末段。查看「CAD 目标」可对照原设计。进入「工位」后可切换「原始网格」。保存菜单可导出当前剩余实体的 STL。

逐件复算
点击「全程校验」，运行到末尾或首次报警。在「报告」里选择「X / Y 侧向复算」检查两侧，点击最大余量项定位偏差。「加密复算」使用更细的 Z 向网格重放。复杂程序可能需要一分钟或更久。材质与装夹页可以查看底面接触，接触颜色仅表示几何接触。
离线打开「三向加工对照.html」，选择零件，拖动分界线对比 5.7 与 5.8、设计与去料、原始网格与曲面显示。详细数据见「三向验收记录.json」。七件中只有冷板通过三向及加密网格，仍有 36 个 STEP 法向点未判定。玫瑰通过两档 Z 向网格，X、Y 检出余量与缺料超差。沿投影方向的材料差值和曲面法向偏差应分别判读。

玫瑰的补充检查
在「三向加工对照.html」选择黄铜玫瑰，向下查看侧向缺料报警区的 STEP 法向复核。45 个红色色块内共检查 405 列，39 列未与原始曲面相交。其余列的 1,738 个交点均未检出法向超差，仍需检查离散测点之间的区域。具体交点、法向和测值见「玫瑰侧向复核.json」。

对照试件
在「打开 → 打开仿真工程」依次载入「对照试件」内同一文件夹的 01、02 两份 .axis，分别运行「全程校验」。
球面凹模　Ø6 平底刀开粗，追加 Ø4 连续变角球刀后默认 Z 向残料由 810.16 降至 22.32 mm³。精修后仍有局部余量超差。
双面窄槽　Ø6 粗刀留下 1,816 mm³，增加 Ø3 清根后两档 Z 向网格的残料均为 0。
双面导轨　只铣正面会遗漏 7,776 mm³ 的底部槽腔，双面加工后默认残料为 0。

从外部 STEP 生成刀路
使用带 NumPy 和 Shapely 2 的 FreeCAD Python，必要时把 AXIS_FREECAD_PYTHON 设为该解释器的完整路径。
在「打开 → STEP / STL 实体分层 CAM」选择球面凹模 STEP，粗刀直径 6、层深 1.5、背面深度 0、仿真间距 0.125、清根刀直径 0。启用默认关闭的「球刀曲面精修」，球刀直径 4、精修行距 0.32、最大摆角 22°。长度单位均为 mm。最大摆角为 0 时固定刀轴。
自动球刀精修用于正面可达区域，背面仍按固定刀轴处理。倒扣、深腔、复杂侧壁需单独规划。内置叶轮的侧刃路径仅适用于该设计。

使用限制
X、Y 是独立复算，实时切削、装夹支撑分析与 STL 使用 Z 向多层材料区间。抽检和网格存在分辨率限制，未判定点需复核。未对具体机床、夹紧力、刀具挠曲、振动、磨损和热变形做实机标定。未报警无法保证零碰撞。软件没有实机控制接口，仿真结果与程序不得直接用于生产或安全放行。
"""


def bundle():
    make_report()
    summary = json.loads((OUT / 'summary.json').read_bytes())
    engine = summary['engine']
    assert engine == sha(APP / 'cnc_engine.dll') == sha(ROOT / 'native/target/release/cnc_engine.dll')
    assert sha(APP / 'data/flutter_assets/cad/advanced/solid_cam.py') == sha(Path(__file__).with_name('solid_cam.py'))
    (APP / '使用说明.txt').write_text(GUIDE, encoding='utf-8-sig')
    for source, name in {
        'index.html': '三向加工对照.html',
        'summary.json': '三向验收记录.json',
        'rose-sides.json': '玫瑰侧向复核.json',
        'die/die.step': '对照试件/球面凹模/球面凹模.step',
        'die/rough.axis': '对照试件/球面凹模/01 平底刀开粗.axis',
        'die/ball.axis': '对照试件/球面凹模/02 连续变角球刀精修.axis',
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
