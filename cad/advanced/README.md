# AXIS 复杂机械零件 · 01

[打开六件总览 FCStd](catalog.FCStd)　|　[总览 STEP](catalog.step)　|　[冷板试切工程](models/plate/plate-trial.axis)

![六件 CAD 模型](overview.png)

这套模型是为 CNC 离线仿真设计的原创试件。长度单位为毫米，角度单位为度。总览中六件按真实尺寸并排摆放，可分别选中。上图从实际导出的 STL 渲染，每格独立缩放，配色只用于区分零件。

## 单件文件

| 名称及主要尺寸 | 关键结构 | 文件 |
| --- | --- | --- |
| 01 分流式扭叶叶轮，Ø144 × 39 | 9 枚主叶片和 9 枚短分流叶片。沿径向 13 截面放样，变高、变厚并带倾角。Ø16 轴孔带键槽 | [FCStd](models/impeller/impeller.FCStd) · [STEP](models/impeller/impeller.step) · [STL](models/impeller/impeller.stl) |
| 02 腹板式渐开线齿轮，齿顶圆 Ø144，总高 26 | 模数 4，34 齿，压力角 20°，齿宽 18。渐开线采样插值，齿根采用 R0.75 圆角。双面薄腹板和 8 个扇窗 | [FCStd](models/gear/gear.FCStd) · [STEP](models/gear/gear.step) · [STL](models/gear/gear.stl) |
| 03 双耳回转支座，142 × 96 × 79 | 双耳中心距 82，轴线高 48，Ø30 贯通轴孔，双侧 Ø40 台阶和端盖孔。侧面特征需要改变加工方向 | [FCStd](models/yoke/yoke.FCStd) · [STEP](models/yoke/yoke.step) · [STL](models/yoke/yoke.stl) |
| 04 蛇形流道冷板，160 × 110 × 18 | 6 段宽 8、深 9 的流道，节距 12，中心线弯曲半径 6。宽 3、深 1.8 的密封圈槽、两个 Ø7 通口和 12 个沉孔 | [FCStd](models/plate/plate.FCStd) · [STEP](models/plate/plate.step) · [STL](models/plate/plate.stl) |
| 05 闭槽圆柱凸轮，法兰 Ø120，总高 73 | Ø96 鼓体，3 周期闭合正弦槽，升程 24，轴向槽宽 10，径向槽深 7。双端台阶与键槽 | [FCStd](models/barrel/barrel.FCStd) · [STEP](models/barrel/barrel.step) · [STL](models/barrel/barrel.stl) |
| 06 三支点轻量化摇臂，159 × 108 × 28 | Ø28、Ø14 和 Ø18 三个阶梯轴孔，外公切线轮廓，双面减重腔、三向筋条和三处贯通窗 | [FCStd](models/rocker/rocker.FCStd) · [STEP](models/rocker/rocker.step) · [STL](models/rocker/rocker.stl) |

单件 FCStd 保留中文命名的建模步骤，可以展开布尔树查看各级几何、隐藏或替换工具体。部分曲面、阵列和基体已固化为 B-rep。要改变齿数、叶片扭转或基体尺寸，可修改 [设计参数](designs.json) 并运行重建脚本。更改主要尺寸时要联动调整固定孔位、圆角和检查点。

总览文件用于查看。用于 CAM 时选取单件同名文件。每个目录中的 base.step 与 *.part.cad.json 是由 text2CAD 创建的初始孔系与基体，preform.step 是冷板试切专用的预制圆角板坯。

## AXIS 5.22 叶轮深部补切

[图形报告](../../reports/axis522/index.html) · [选刀记录](../../reports/axis522/selection.json) · [刀具顺序复算](../../reports/axis522/planning-replay.json) · [STEP 下界](../../reports/axis522/ball-limits.json) · [联动段](../../reports/axis522/engagement.json)

### 如何重放

直接在发布版打开「试切工程」内的分流式扭叶叶轮，或在「零件库」选择同名零件并开启「优化工序」。打开验收报告，在「连续五轴扫掠」点击「回放补切联动段」。机时约 5740.92 分钟，综合复算量较大。报告中的剖面和切削回放均来自实际仿真结果。

### 规划过程与边界

- 在 5.21 叶轮原工程上用 `rest_blank` 从规则毛坯分别计算 0.25 和 0.125 mm 的完整余料区间。转序数据只用于预演。发布程序保留 5.21 的所有切削块，替换末尾的 M30 并追加四道补切。综合验收从原始毛坯重新开始。
- `hub522.py` 使用本件的回转母线、九对叶片和 STEP 放样面。刀位均在最终工件基准下，以 mm 和度表示。用目标网格的球心接触查询划分可进刀区间。在轮毂锥面、叶片背面、指向通道开口的变角刀路和叶根双面偏置交线上生成候选。平刀试算是另外的一组对照，不直接套用球刀刀位。
- `route_plan` 的输入是已加载主网格的余料工程、同一工序的细网格区间以及按实际刀号分组的 XYZAC 刀尖路径。先按 NC 输出精度重新解析，检查相邻路径的连接，再在两份独立余料上试切。任一网格报警立即回滚，允许反向重试或拆段后重新进退刀。对整组路径含换刀再复算两次分辨率，只允许降低进给，并验证切削运动不变。选刀取两个去料体积的较小值排序，平局按用时。未通过的候选不能入选。调用方需确保两份余料属于同一几何和前序。
- `sweep_guard` 从翻面结束后、A0 且 Z≥3 的安全段起查，对每一插补段检查目标三角面。对刀球、圆柱刀身、刀杆、刀柄及主轴包络建立两端凸包，以旋转二阶导数上界扩大包络。以弧度计，弦偏差界为 R × (|ΔA| + |ΔC|)² / 8。用凸集支撑平面排除三角面，无法证明分离就继续对半细分或判为未通过。C 轴整圈转动保留原角差。0.002 mm 是相对目标离散网格的检查间隙。动态余料、夹具和换刀走各自的仿真联锁。
- `ball_limits522.py` 对近似平面有实体支撑的盘底和键槽端面给出必要条件。球半径为 r，名义接触中心为 c₀，欲切至法向余料 h，则球心需落在以 c₀ 为中心、半径 √(2rh−h²) 的球内。若另一 STEP 面上一点距 c₀ 为 d 且 d + √(2rh−h²) < r，球头必与该面相交。该局部判断仅限给定球刀。未排除的姿态仍须经过扫掠、刀柄、机床和支撑检查。
- 轮毂半径 15–19 mm 的余料减少约 81.72%。独立 STEP 点 34、99、103 分别余留约 0.10376、0.23346、0.20822 mm。点 98 由约 0.05754 降至 0.04594 mm。主网格、局部加密和网格法向仍不合格。不能把抽检点的通过率用作整件放行结论。

### 本机复算

以下命令在工程根目录运行，依赖 FreeCAD Python、NumPy、已有 5.21 的报告和工程、按当前源码构建的 5.22 Release 目录。重算候选会写入 `build/axis522`。执行 `stage522.py wall flank pivot seam` 会更新内置工序差异和工程，随后需要重新构建 Windows Release 并复制到 `build/AXIS-CNC-v5.22.0`。

```powershell
$py = 'H:/software/freecad/bin/python.exe'
$env:PYTHONUTF8 = '1'
$env:RAYON_NUM_THREADS = '7'
$env:OPENBLAS_NUM_THREADS = '1'
& $py -B cad/advanced/stage522.py seed
& $py -B cad/advanced/hub522.py release wall 9 .27 hub .003 240
& $py -B cad/advanced/hub522.py release deck 9 .27 deck .01 225 wall
& $py -B cad/advanced/hub522.py release flank 9 .27 flank .01 225 wall
& $py -B cad/advanced/hub522.py release pivot 9 .31 pivot .012 220 flank
& $py -B cad/advanced/hub522.py release seam 9 .27 seam .002 200 pivot
& $py -B cad/advanced/stage522.py wall flank pivot seam
```

完整验证及打包如下。选刀记录在两个 JSON 解析器之间往返时仅对候选元数据的浮点值容许一个末位差。整件程序、刀表、网格、余料区间、几何公差和真实回放结果另行核对。

```powershell
& $py -B cad/advanced/test_route522.py
& $py -B cad/advanced/repeat522.py
& $py -B cad/advanced/repeat522.py audit
& $py -B cad/advanced/verify_axis522.py
& $py -B cad/advanced/check_bowl522.py
& $py -B cad/advanced/verify_resize522.py
& $py -B cad/advanced/ball_limits522.py
& $py -B cad/advanced/section522.py before
& $py -B cad/advanced/views522.py
& $py -B cad/advanced/zones522.py
flutter test --no-pub --dart-define=AXIS_REPORT=axis522 cad/advanced/verify_ui_test.dart
& $py -B cad/advanced/package_axis522.py
node cad/advanced/test_axis522_report.cjs
& $py -B cad/advanced/check_release522.py
```

## AXIS 5.21 叶轮精修与进给预演

[逐件和分区对照](../../reports/axis521/index.html) · [异常点可达方向](../../reports/axis521/access.html) · [球刀接触抽检](../../reports/axis521/contact-check.json) · [候选对照](../../reports/axis521/candidates.json) · [负载调整记录](../../reports/axis521/feed.json)

沿用下方 5.20 运行环境和历史工程。以项目根目录为工作目录，使用 `build.ps1` 构建 5.21，将完整 Release 目录的内容放到 `build/AXIS-CNC-v5.21.0`。保留 `reports/axis520` 和原发布 DLL 以便逐点比较。

### 重做叶轮工序

仓库已带 [精修差异](process521/impeller.json)。只验证现有程序时跳过本节。离线规划采用本件 STEP 的 9 对叶片及 40° 周期。修改 CAD 之后需重新识别放样面、校核装夹和选刀。不要直接套用相同参数。生成器保留原工序到盘底精修之前，重新计算 T5 轮廓、T8 球心和姿态，按原毛坯的实际去料量限制进给。

```powershell
$py = 'H:/software/freecad/bin/python.exe'
& $py -B cad/advanced/impeller521.py 1.8 hub_guard best18
& $py -B cad/advanced/impeller521.py 1.6 hub_guard best16
& $py -B cad/advanced/impeller521.py 1.6 tight fast16
& $py -B cad/advanced/impeller521.py 1.6 innerb angle16
& $py -B cad/advanced/impeller521.py 1.6 inner inner16
& $py -B cad/advanced/impeller521.py 1.6 hub_guard_inner both16
& $py -B cad/advanced/screen521.py inner16
& $py -B cad/advanced/screen521.py both16
```

`stage521.py inner16` 会改写精修差异、试切工程和限速记录，需要重建 Windows 客户端。然后运行 `compare521.py` 汇总候选。检查脚本同时核对原始 CAD、公差、工件和刀具表，禁止把未完成的支撑报警候选当成可用工序。阶段性对照文件在 `build/axis521`。

### 重放已发布的工程

```powershell
$py = 'H:/software/freecad/bin/python.exe'
cargo clippy --manifest-path native/Cargo.toml --release --all-targets -- -D warnings
cargo test --manifest-path native/Cargo.toml --release -- --include-ignored --test-threads=3
dart analyze lib test cad/advanced/verify_ui_test.dart
flutter test --no-pub
& $py -B cad/advanced/verify_axis521.py
& $py -B cad/advanced/check_bowl521.py
& $py -B cad/advanced/verify_resize521.py
& $py -B cad/advanced/test_impeller521.py
& $py -B cad/advanced/zones521.py
& $py -B cad/advanced/check_contact521.py
& $py -B cad/advanced/access521.py
flutter test --no-pub --dart-define=AXIS_REPORT=axis521 cad/advanced/verify_ui_test.dart
& $py -B cad/advanced/package_axis521.py
node cad/advanced/test_axis521_report.cjs
node cad/advanced/test_access521.cjs
& $py -B cad/advanced/check_release521.py
```

`zones521.py` 积分 584 个 XZ 剖面的多层余料，核对合计与主网格体积。盘底分量按区间下端距 Z = −32 mm 小于 0.0001 mm 归类。`check_contact521.py` 读取实际提交的 T8 NC，对每个进给段抽查五个参数位置。`access521.py` 仅诊断未解及超差测点，检测范围为 A 轴 0–35°、C 轴每 5° 一个方向，检测球径增加 0.01 mm，试算球心按法向保留 0.015 mm。测点不参与拟合刀路或修改判定。方向图作为工作区附加诊断单独提供。

## AXIS 5.20 刀路重建与全流程复验

[精修前后](../../reports/axis520/index.html) · [完整测点](../../reports/axis520/STEP-probes.csv) · [程序工程](../../reports/axis520/projects) · [解包一致性](../../reports/axis520/package-check.json)

在项目根目录运行，沿用 5.19 的工具环境，保留历史发布 DLL、原始 STEP / STL、测点和验收输出。先用项目的 `build.ps1` 构建，把完整 Release 目录内容放到 `build/AXIS-CNC-v5.20.0`。本机使用 FreeCAD 自带的 Python，原生渲染和回放检查需要可用的 wgpu 适配器。

```powershell
$py = 'H:/software/freecad/bin/python.exe'
& $py -B cad/advanced/test_select520.py
& $py -B cad/advanced/rebuild_axis520.py
& $py -B cad/advanced/verify_axis520.py
& $py -B cad/advanced/check_bowl520.py
& $py -B cad/advanced/verify_resize520.py
& $py -B cad/advanced/search_axis520.py
cargo clippy --manifest-path native/Cargo.toml --release --all-targets -- -D warnings
cargo test --manifest-path native/Cargo.toml --release -- --include-ignored --test-threads=1
dart analyze lib test cad/advanced/verify_ui_test.dart
flutter test --no-pub
flutter test --no-pub --dart-define=AXIS_REPORT=axis520 cad/advanced/verify_ui_test.dart
& $py -B cad/advanced/package_axis520.py
node cad/advanced/test_axis520_report.cjs
& $py -B cad/advanced/check_release520.py
```

- `rebuild_axis520.py` 默认只核对，不安装候选。两件曲面从原工序前缀通过 Rust 导入规划器重新求解。五件轮廓以各自预选的刀号、切深和翻面次序为约束，按每层上方的累计投影求可达轮廓。玫瑰基于现有的球刀扫面顺序复算接触深度。三个已合格对照件保留原程序。显式 `--install` 会改写选定工程和静态资源，之后需重建客户端，再跑完整验收。
- `search_axis520.py` 是六个零件库工件的离线候选搜索。重算刀位、回放 NC，拒绝报警、支撑失效、缺料增加或 STEP 抽检退步的候选。通过初筛后按余料更少、机时更短排序。可用 `--max-minutes` 限制单件整段机时，用 `--extra-impeller-diameter` 试算指定直径的叶轮 T8。需要额外校核刚度和刀具可用性。结果写入 `reports/axis520/search-工件标识.json`，候选工程存入 `build/axis520`，不会自动替换已发布的程序。初筛省略侧向和加密回放，不能作为综合达标依据。
- `verify_axis520.py` 从发布 DLL 读取内置工序或加载随包工程，校验目标几何、毛坯、夹具、公差、程序签名和配套 STEP / STL，再做综合验收。独立 STEP 抽检沿用原测点顺序，偏差为正表示余料，为负表示缺料，空值表示法向未解。
- `package_axis520.py` 使用临时解压目录中的 DLL 和工程逐件重放，检查主网格、全局和局部加密、侧向、法向、支撑、转轴去料及综合判定。只有结果一致才发布 ZIP。三维复核按单个三角形求公差邻域与射线的交集，再合并相接区间。该诊断基于离散网格，不覆盖原有的截面和法向结论。

## AXIS 5.19 五轴动程和独立几何验收

[逐件报告](../../reports/axis519/index.html) · [偏心球窝](../../reports/axis519/import/bowl/bowl.axis) · [球窝 STEP](../../reports/axis519/import/bowl/bowl.step) · [验收数据](../../reports/axis519/summary.json)

需要带 FreeCAD、NumPy 和 Shapely 的 Python 以及 Windows x64、Flutter、Rust、Node 和 wgpu 适配器。用项目根目录作为工作目录。保留 5.16 的十个基准工程、对应导入模型及 STEP 测点。CMake 使用环境变量 `CARGO_TARGET_DIR` 指定的 Cargo 构建目录，未设置时使用 `native/target`。

先用 `./build.ps1` 生成当前版本。仓库已带球窝试件。需要重新生成时才运行下面两行，从解析球面和长方体布尔差开始生成 STEP、STL、NC 和工程。确认生成的工程与配套报告使用同一版引擎。

```powershell
python -B cad/advanced/flow519.py build/windows/x64/runner/Release/cnc_engine.dll --save
./build.ps1
```

把完整的 `build/windows/x64/runner/Release` 放入 `build/AXIS-CNC-v5.19.0`，然后依次执行以下命令。报告生成前需通过全部 11 个试件的检查。逐件回放脚本也可以在命令末尾指定零件标识，例如 `bowl impeller`。

```powershell
cargo test --manifest-path native/Cargo.toml --release -- --include-ignored --test-threads=1
cargo clippy --manifest-path native/Cargo.toml --release --all-targets -- -D warnings
python -B cad/advanced/verify_axis519.py
python -B cad/advanced/check_bowl519.py
python -B cad/advanced/verify_resize519.py
dart analyze lib test cad/advanced/verify_ui_test.dart
flutter test --no-pub
flutter test --no-pub --dart-define=AXIS_REPORT=axis519 cad/advanced/verify_ui_test.dart
python -B cad/advanced/package_axis519.py
python -B cad/advanced/check_release519.py
node cad/advanced/test_axis519_report.cjs
```

- `verify_axis519.py` 从正式 DLL 加载七件内置程序和四件导入工程。对照程序、装夹及几何，运行综合验收，按独立 STEP 法向复测。球窝的机舱图取自联动单段去料峰值所在行程。
- `check_bowl519.py` 沿 R13 解析球面的法线测量 4,096 点，包括 X/Y 两个侧向峰值附近。再用同样的时刻和刀尖姿态输出跟刀画面。球面法向测值与原始侧向判定分开保存。
- `verify_resize519.py` 复测三种尺寸及往返切换，对比刀位、去料、轴速度和加速度，逆序检查换刀交接。计时只覆盖原生帧。
- `package_axis519.py` 对解包后的应用逐文件核对，在新进程用解出的 DLL 重载 11 份工程。比较程序、旋转时间、支撑、主网格与法向，校验成功后生成正式 ZIP 和 SHA-256。传入 `--report` 可以单独更新离线页面。

## AXIS 5.16 复算精修刀路

以下命令在仓库根目录运行。使用支持 FreeCAD、NumPy、Shapely 的 Python、Flutter、Rust 和有 wgpu 适配器的 Windows x64 环境。先运行 `./build.ps1`，将 `build/windows/x64/runner/Release` 的完整输出复制到 `build/AXIS-CNC-v5.16.0`。本轮七件从零件库调入，三件从随程序发放的 STEP 派生工程调入，核对上轮的 STEP、STL、CAM 脚本和工程摘要。两轮使用相同的毛坯与取样点。对照数据在 `reports/axis515` 和 `reports/precision/step`，保留这些文件。

```powershell
python -B cad/advanced/test_finish516.py
python -B cad/advanced/verify_axis516.py
python -B cad/advanced/repeat516.py
python -B cad/advanced/verify_keyways516.py
python -B cad/advanced/compare_frames516.py
python -B cad/advanced/check_handoffs516.py
dart analyze lib test cad/advanced/verify_ui_test.dart
flutter test --no-pub
flutter test --no-pub --dart-define=AXIS_REPORT=axis516 cad/advanced/verify_ui_test.dart
cargo fmt --manifest-path native/Cargo.toml --check
cargo clippy --manifest-path native/Cargo.toml --release --all-targets -- -D warnings
cargo test --manifest-path native/Cargo.toml --release -- --include-ignored --test-threads=1
python -B cad/advanced/package_axis516.py
python -B cad/advanced/check_release516.py
node cad/advanced/test_axis515_report.cjs axis516
```

- [新工序](process516/)由 5.15 基准程序的校验值、按原程序字节位置定义的编辑段和整套刀具表组成。桌面程序核验基础 CAD 与两级程序，再将合成的 NC 交给常规解析器。程序、刀库和设计必须与可编辑工程一致。齿轮让出 T8 给键槽刀，凸轮将原来两把同刃径同伸出的 Ø7.6 工序合并到 T3，释放 T2。变更后的刀柄随刀具表参与校验。
- 如需**从上版重新生成工序**，先用含新容量限制的内核执行 `python -B cad/advanced/extra_flanks516.py`，再运行 `python -B cad/advanced/plan_axis516.py --regenerate`。脚本重新生成叶间补切记录、四组 NC 编辑段、工程以及复算输入。更新工序后重新构建 Windows 版并执行上面的验证。只复测随仓库保存的工序无需重复规划。
- [槽壁几何](flank_envelope.py)先把三角面裁到刀具端平面，再对所有原边和新裁边求刀具圆盘支持高度。模型补偿还与理想曲线槽的径向约束取交集。[叶轮轮毂](hub516.py)使用球心法向偏置，从主轴侧查找第一接触面，只连接相邻可达段。切削间隙、夹具与非切削段继续由仿真检查。
- [机床视图换刀复测](check_handoffs516.py)检查四个新程序中最后一次换刀。按换刀各阶段的中点采样，交替切换窗口大小，核对主轴旧刀、空主轴和新刀的顺序，检查主轴停转、冷却关闭和去料量不变。工具编号和时刻保存在 [handoffs.json](../../reports/axis516/handoffs.json)。
- [键槽复测](verify_keyways516.py)依照原 STEP 面号、键槽宽度及壁端位置，比较六个探点和翻面交接处的 66 个附加点。对距角点 d、留量 c、刀具半径 r，在圆角段预测余量为 `c + r − sqrt(r² − (r + c − d)²)`。按这个模型反解的上界只约束该点。完整结果见[复测数据](../../reports/axis516/keyways.json)。
- [逐件复算](verify_axis516.py)对十件执行全套检查，允许在命令后追加零件键名分组运行。对照组只排除侧向检查的耗时字段，保留几何、异常点、支撑、接触及方向结果。打包后从 ZIP 提取内核并回放十份工程，摇臂及三件达标件复查综合指标，其余六件复查终态去料、法向和支撑。详见[报告](../../reports/axis516/index.html)和[打包回执](../../reports/axis516/package-check.json)。

## AXIS 5.15 多方向补切、三维验收和十件试切

从仓库根目录运行，以下 `python` 使用含 FreeCAD、NumPy、Shapely 的 Python 解释器。需要 Windows x64、wgpu 适配器、Flutter 和 Rust，离线网页测试使用 Node.js。七件的原始 CAD、CAM、`reports/axis514/axis-check.json`、`reports/axis513/boss/measurements.json` 及 `reports/precision/step` 用于对照。新工序位于 `cad/advanced/process`，新试件的可编辑文件位于 `cad/advanced/validation`。下面以已经生成的工序及试件为输入。

```powershell
python -B cad/advanced/test_process_cam.py
python -B cad/advanced/test_boss_cam.py
cargo fmt --manifest-path native/Cargo.toml --check
cargo clippy --manifest-path native/Cargo.toml --release --all-targets -- -D warnings
cargo test --manifest-path native/Cargo.toml --release -- --include-ignored --test-threads=1
dart analyze lib test cad/advanced/verify_ui_test.dart
flutter test --no-pub
./build.ps1 -Offline
$app = 'build/AXIS-CNC-v5.15.0'
New-Item -ItemType Directory -Path $app -Force | Out-Null
Get-ChildItem -LiteralPath 'build/windows/x64/runner/Release' |
    Where-Object Name -ne 'log' |
    Copy-Item -Destination $app -Force -Recurse
python -B cad/advanced/verify_axis515.py
python -B cad/advanced/verify_rocker515.py
python -B cad/advanced/verify_hotspots515.py
python -B cad/advanced/verify_resize515.py
flutter test --no-pub cad/advanced/verify_ui_test.dart
python -B cad/advanced/package_axis515.py
node cad/advanced/test_axis515_report.cjs
```

- 如果需要重新生成零件库工序，在构建前执行 `python -B cad/advanced/plan_axis515.py`，默认读取上一次构建的 5.15 库。也可提供兼容的 DLL 路径及一个或多个零件键。脚本读取原始 NC、生成候选程序、以双层网格预演，并写入带原程序指纹的增量刀路和 `reports/axis515/projects` 下的可编辑工程。之后重建 DLL，再执行上述回放。正反面深度和特定倒角按目录试件设计，任意导入件走通用 CAM。
- `verify_axis515.py` 对照程序、工程、装夹和几何，使用本次发布的内核对十件执行 `inspect_all`，保存终态图像。末三件由 FreeCAD 重新建模、导出 STEP，再用发布目录中的 CAM 脚本生成。CAD 曲面取样由 `step_probes.py` 完成，原始 STEP 与 STL 校验值都必须匹配。源模型或刀路变化时，应重新验证并同步三个内置试切工程。
- `verify_rocker515.py` 把同一 NC 的末道 R19 外壁精修单独移除后重放，核对 32,000 个外壁测点及原超差位置周围 81 点。凸台和倒角另外测 164,520 点。`verify_hotspots515.py` 选取待复核件的各方向极值，向最近 STEP 面重投影，再在曲面参数域内局部测量。遇到非唯一面、锐边或量程外点会保留未决状态。局部结果不改变整件判定。
- `verify_resize515.py` 从可编辑工程恢复加工，检查缩放、实际去料和同一换刀时刻的往返跳转。计时只涵盖原生帧。`verify_ui_test.dart` 在宽窄窗口显示十份实际验收结果并展开孔径记录，另测多方向预演。
- `package_axis515.py` 核对程序和工程校验值、ZIP CRC、十件重放结果及四件追加的综合验收。用独立进程加载压缩包内的 DLL。成功后写入 [发布包校验](../../reports/axis515/package-check.json)。[离线交互报告](../../reports/axis515/index.html) 内嵌终态截图，支持地址片段 `#rocker`、`#rose`、`#impeller` 等。

## AXIS 5.14 凸台外壁及根部成形

使用带 NumPy 和 Shapely 的 FreeCAD Python，从仓库根目录运行。保留 5.13 程序目录及 `reports/axis510/after`、`reports/axis513/boss/measurements.json`。更新摇臂 CAM 后重新构建 Windows Release，将程序和依赖放入 `build/AXIS-CNC-v5.14.0`。

```powershell
python -B cad/advanced/solid_cam.py rocker
python -B cad/advanced/test_boss_cam.py
# 在此处重新构建并放置 Windows 发布版
python -B cad/advanced/verify_axis514.py
python -B cad/advanced/package_axis514.py
```

`boss_roots` 根据三角面共享边连接斜面，校验两圈边界的高度、同心度、锥度和相邻面类型。匹配同轴上沿时另验净空。保留平尖尺寸，按斜面高度计算 90° 成形刀直径。整圈刀路使用 G3，原刀路在末尾停主轴后接入。导入器的 `--boss-finish` 会先用平底刀分层预清料，避免直接让成形刀切完整余量。

`verify_axis514.py` 可分别运行 `inspect`、`external`、`regress`。第一项复算三处 STEP 法向偏差和径向截面，回放刀库交接前后、加密材料网格并重开工程。第二项用发布包的脚本分别导入摇臂 STEP、STL，再测同一批根部、圆柱壁和平台点。第三项对其余六件执行整段加工，将各自的原始 STL、程序、支撑及三维验收与基线逐件对比。查看[实测报告](../../reports/axis514/index.html)。

## AXIS 5.13 直边显示与材料回归

在仓库根目录使用带 NumPy 的 FreeCAD Python 和支持 wgpu 的显卡。保留 `build/AXIS-CNC-v5.12.0`、`reports/axis512/cases.json` 和 `reports/axis511` 下的 `projects`、`checked`。将新的 Windows Release 放入 `build/AXIS-CNC-v5.13.0`。结果保存在 [reports/axis513](../../reports/axis513/)。

```powershell
python -B cad/advanced/verify_axis513.py
python -B cad/advanced/package_axis513.py
```

第一条命令可追加 `edges`、`cases` 或 `timing` 单独运行。第二条命令生成离线报告和 ZIP，逐个比对文件哈希，再从 ZIP 取出动态库，复算切削、干涉、摇臂补切和三种画质的图像。

- `edges` 取内置摇臂终态、工位相机和 T4。896 × 648 下对左边第 305 至 408 列、右边第 320 至 403 行定位亮度过渡。超宽屏按高度换算同一窗口。检查直边拟合残差、局部明暗差、刀尖小窗、位姿、原始 STL 和材料验收。像素结果受显卡及驱动影响。
- `cases` 重放五个补切工程和两件内置程序。依次请求常规、实时、四轮静止和常规帧，核对首尾图像及各帧状态，导出原始 STL 与基线逐件比对。
- `timing` 在摇臂补切工程的 744.4 秒和 29458.67 秒起连续切削并旋转 65 帧。普通窗口取 896 × 648，超宽屏沿用 5.12 的 2752 × 1174 性能基准。计时排除首次定位与 Flutter 合成。

`cnc_frame` 继续使用原有参数。标志位 26 请求实时超采样，位 23 至 25 编码静止细化轮次 1 至 4。每轮用一对相反偏移，时间、相机、尺寸或视图变化时放弃旧累积。宽高各加倍的光栅连同刀尖区域最多 4,194,304 像素。超出预算时按原尺寸渲染。采样偏移只作用于主视图投影，测量和状态矩阵仍使用中心投影。

## AXIS 5.12 轮廓重建与七件复核

在仓库根目录用带 NumPy 的 FreeCAD Python 运行。将 Windows Release 放在 `build/AXIS-CNC-v5.12.0`，保留 5.11 程序目录以及 `reports/axis511/projects`、`reports/axis511/checked` 作为对照。输出写入 `reports/axis512`。

```powershell
python -B cad/advanced/verify_axis512.py
python -B cad/advanced/regress_axis512.py
python -B cad/advanced/package_axis512.py
```

1. 从摇臂两种 STL 重新切片，检查侧壁、三个凸台、轴孔、边界相切段和倒放一致性。用三角形顶点独立计算体积、退化面和有向边配对。
2. 读取两版同位置的 GPU 图像。逐件复核程序、原始网格 STL 指纹、三维余量、去料和支撑。计时只覆盖原生 FFI 调用，跳转时间单列。
3. 生成离线对比页与压缩包，校对每个文件，再从压缩包取出引擎和摇臂工程，执行干涉、解析、切削、反向跳转和轮廓导出检查。

## AXIS 5.11 补切工程的生成与复核

在仓库根目录运行，使用带 NumPy 的 FreeCAD Python。Windows Release 放入 `build/AXIS-CNC-v5.11.0`，原始对照试件、七件终态和 STEP 测点分别取自 `build/AXIS-CNC-v5.10.0/对照试件`、`reports/axis510/after` 与 `reports/precision/step`。源数据保持不变。完整复算会写入 `reports/axis511`，较大零件耗时数分钟。

```powershell
$env:PYTHONUTF8 = '1'
& 'H:/software/freecad/bin/python.exe' -B cad/advanced/plan_axis511.py
& 'H:/software/freecad/bin/python.exe' -B cad/advanced/verify_axis511.py
& 'H:/software/freecad/bin/python.exe' -B cad/advanced/package_axis511.py
```

1. `plan_axis511.py` 检查原 NC 哈希与终态，在两档网格预演，确认未改变原工件，写入 `after` 预演记录和 `projects` 工程。冷板、玫瑰的默认网格没有余量超差，检查补切请求会被拒绝。
2. `verify_axis511.py` 重新打开保存的工程，逐个采样换刀、快进和回退，复算两档 Z 向及 X/Y 向几何，检查 STEP 法向测点，导出 STL 并独立积分，保存 `checked` 结果。前两条命令均可追加 DLL 路径和零件键，例如 `build/AXIS-CNC-v5.11.0/cnc_engine.dll rocker`。
3. `package_axis511.py` 检查上述数据来自相同内核和目标，打包离线 HTML、工程、七件去料 STL 与发布版，再从解压目录回放五件补切工程和六件对照试件，核对七个原始 CAD 与 NC 的哈希。

## AXIS 5.10 终态剖面和精修复核

[七件对照](../../reports/axis510/index.html) · [三向记录](../../reports/axis510/summary.json) · [加工后 STL](../../reports/axis510/stock-stl.zip) · [程序重生成比对](../../reports/axis510/regenerated.json) · [发布包检查](../../reports/axis510/package-check.json) · [全部剖面积分](../../reports/axis510/sections-check.json)

[blade_cam.py](blade_cam.py) 使用 STEP 对应的主叶与分流叶放样面。九组叶片保留 144 条预加工路径，并增加 2,160 条 Ø2.7 球刀精修路径，覆盖两侧叶面、叶顶、根部和轮毂可达区。28° 倾斜分度路径允许进入轮毂半径 17 mm 以外的通道，邻叶遮挡仍受投影面约束。此策略依赖现有叶面参数、九重对称和具体刀具。

[rest_cam.py](rest_cam.py) 在闭槽圆柱凸轮的每个回转位置检查刀底圆盘与刀杆覆盖的相位，求两侧槽壁允许的刀心高度区间。[edge_cam.py](edge_cam.py) 为叶轮和凸轮添加双面键槽，为三件添加 V 形刀倒角。齿轮及凸轮的窄台阶另用 Ø1.6 V 形刀。叶轮翻面前先从背面开孔。

复现时使用项目根目录、带 NumPy 和 Shapely 2 的 FreeCAD Python。先构建 Windows 版并将 Release 文件完整放入 `build/AXIS-CNC-v5.10.0`，保证该目录的 DLL 与 `native/target/release/cnc_engine.dll` 一致。保留 5.9 发布目录中的对照试件、`reports/axis59/after` 及 `reports/precision/step` 的原测点。复核会更新 `reports/axis510`，重新生成对照页、Windows 压缩包和单独的七件 STL 压缩包。

```powershell
$py = 'H:/software/freecad/bin/python.exe'
& $py -B cad/advanced/verify_axis510.py
& $py -B cad/advanced/package_axis510.py
& $py -B cad/advanced/check_cam_generation.py
& $py -B cad/advanced/check_sections.py
```

最后两步单独验证可重现性。`check_cam_generation.py` 在内存中重建三件程序，逐字比对 NC、核对装夹与刀具参数，并检查程序与发行库中的指纹。`check_sections.py` 读取解压目录中的动态库，在每张 XZ 和 YZ 剖面逐列累加材料区间，再乘相邻剖面的间距。每个方向单独与同一份默认 Z 向报告比较实料、余料和缺料体积。该检查用于发现切片索引、相交或积分错误。

若需重新编程，先用含 `ball_contacts` 的 Rust 发行库执行 `& $py -B cad/advanced/solid_cam.py gear barrel impeller`，再重新构建应用与复核。此命令覆盖三件的 cam.json。只做回放时直接使用发布内核即可。

两档 Z 向网格核查体积、超差列、连通与支撑，X 和 Y 分别重放。每个终态剖面均从默认 Z 向网格提取，并由区间长度与列宽重新积分。原始 STEP 的法向测点与 5.9 一致，冷板使用已校验的预制坯边界。仿真回放检查了 39 次换刀，逐次验证刀具归属、主轴停转、刀库位置、退让、回跳与去料量。压缩包解压后另运行六份工程、停机与切削对照、七套 CAD 和程序指纹校验及 GPU 绘制。

## 历史版本 AXIS 5.9 换刀复核

[逐次换刀和七件结果](../../reports/axis59/index.html) · [复核数据](../../reports/axis59/summary.json) · [发布包检查](../../reports/axis59/package-check.json)

先生成 5.9 Windows 发布目录 `build/AXIS-CNC-v5.9.0`，保留 5.8 试件、reports/axis58/after 和 reports/precision/step 下同一批测点。使用带 NumPy 的 FreeCAD Python。在项目根目录执行下列命令。录像另需 PATH 中有支持 libass 和 libx264 的 FFmpeg。

```powershell
$py = 'H:/software/freecad/bin/python.exe'
& $py -B cad/advanced/verify_axis59.py
& $py -B cad/advanced/check_tool_changes.py
& $py -B cad/advanced/record_exchange.py
& $py -B cad/advanced/package_axis59.py
```

每条换刀周期划分为接近、定向、送入、松刀、抬升、分度、落座、锁紧、退出、返回。每段均匀抽查十二个时刻以验证刀具唯一性、刀位、主轴空载、Z 向退让和去料量。交接期间不允许增加去料。到达终点后回跳到换刀前、中、后的固定时刻复查状态。部署包额外核对所有文件、六份仿真工程、七件目标和 NC 指纹以及不同帧尺寸下的渲染和切削。

## AXIS 5.8 连续五轴与三向复核

[交互对照](../../reports/axis58/index.html) · [数值与指纹](../../reports/axis58/summary.json) · [发布包复查](../../reports/axis58/package-check.json) · [球面凹模 STEP](../../reports/axis58/die/die.step)

[blade_cam.py](blade_cam.py) 从叶轮 STEP 选取主叶和分流叶的背侧 B 样条面，按面法向补偿球心，在完整目标网格上检查邻叶遮挡后求刀尖和 A/C 姿态。一对叶片生成 16 条路径，绕轮心复制九次。该程序依赖专用叶面参数及九重对称。重新生成内置叶轮程序时，先构建含 `ball_contacts` 的 Rust 动态库，或将 `AXIS_CAM_DLL` 指向该库，再运行 `solid_cam.py impeller`。这会更新模型目录的 cam.json，需重新构建发布库才会反映到内置刀路。

外部曲面用 [ball_cam.rs](../../native/src/ball_cam.rs) 求滚动球刀与三角面、有限边和顶点的接触。精修沿正面可见包络往复，摆角设为 0 时固定刀轴。姿态与中间采样处检查间隙，断开受阻段。离散检查可能遗漏局部干涉，须保留后续回放和几何复核。球面凹模包含 Ø6 平底刀开粗及追加 Ø4 球刀精修的两套工程，行距 0.32 mm，摆角上限 22°。

[lateral.rs](../../native/src/lateral.rs) 沿 X、Y 轴各自重建毛坯、目标和刀具扫掠材料区间。各向偏差独立判读，不能将三份体积相加。三向网格与法向抽检可能给出不同的结果，原始 STL 仍由 Z 向材料网格导出。所有工件的网格余量和缺料限值分别为 0.05、0.02 mm。

在仓库根目录运行以下命令。需要带 NumPy 和 Shapely 2 的 FreeCAD Python、5.7 和 5.8 发布目录、与新版匹配的 native/target/release/cnc_engine.dll。保留 reports/precision/after 下的 5.7 基线和 reports/precision/step 中的原始测点。复核脚本会更新 reports/axis58。最后两步生成并校验发布包。

```powershell
$py = 'H:/software/freecad/bin/python.exe'
$dll = 'build/AXIS-CNC-v5.8.0/cnc_engine.dll'
& $py -B cad/advanced/verify_axis58.py $dll
& $py -B cad/advanced/verify_rose_sides.py
& $py -B cad/advanced/verify_curve.py $dll
& $py -B cad/advanced/verify_rest.py $dll reports/axis58/slots
& $py -B cad/advanced/verify_solid_cam.py --dll $dll --out reports/axis58/rail
& $py -B cad/advanced/package_axis58.py
& $py -B cad/advanced/check_axis58_package.py
```

## 历史版本 AXIS 5.7 复核

[七件对照](../../reports/precision/index.html)可以拖动分界线比较旧刀路、新刀路、CAD 和原始网格。每一张去料图均由相应版本的发布内核运行到终点后生成。图中隐藏了刀具和夹具。STEP 和目标 STL 不会直接填入余料。独立的对照模型和试验程序见 [双面窄槽](../../reports/precision/slots) 和 [双面导轨](../../reports/precision/rail)。

5.7 在原刀路上增加了 [rest_cam.py](rest_cam.py) 的特征加工。支座在 A90 侧铣耳顶、轴承孔和端盖孔。凸轮在 A90 下回转十圈，逐圈切入再修侧壁。叶轮换刀后用 28° 倾角对九组叶道分度清理。摇臂和齿轮分别用 Ø4 和 Ø2 刀精修。五件均还存在局部余量超差。外部模型导入支持较小直径的清根刀，专用分度和回转程序只适用于对应的设计。

以下命令在仓库根目录运行，需本机 FreeCAD Python、NumPy、Shapely 2 和两版发布目录。脚本会更新 reports/precision 中对应的文件。发布内核、刀路、目标文件和去料 STL 的指纹保存在 [summary.json](../../reports/precision/summary.json) 及逐件记录中。

```powershell
$py = 'H:/software/freecad/bin/python.exe'
$dll = 'build/AXIS-CNC-v5.7.0/cnc_engine.dll'
& $py -B cad/advanced/step_probes.py
& $py -B cad/advanced/verify_precision.py build/AXIS-CNC-v5.6.0/cnc_engine.dll before
& $py -B cad/advanced/verify_precision.py $dll after
& $py -B cad/advanced/verify_rest.py $dll
& $py -B cad/advanced/verify_solid_cam.py --dll $dll --out reports/precision/rail
& $py -B cad/advanced/report_precision.py
```

应用内的曲面法向抽检从三角网格起步，在大偏差处局部加密。上面的 STEP 脚本直接在 FreeCAD 裁剪曲面上另取一批点，沿同一组刀具运动复核。超出搜索窗口、预制坯边界和部分刀尖轮廓可能无法判定。两档实体均达标的冷板和玫瑰也应检查这些结果。导出体积按二进制 STL 三角形重新积分，验证文件与仿真余料的一致性。体积一致无法排除局部形状偏差。

## 历史基线 · AXIS 5.3.1

点击「零件库」查看 CAD 目标，用「播放去料」演算刀具扫掠，或运行「全程校验 → 报告」。五件分层 CAM 从上方投影出各层的遮挡轮廓，按平底刀半径偏置后生成等高刀路。齿轮、双耳支座、圆柱凸轮和摇臂先加工背面。翻面沿 X 轴将余料每列的材料区间反序映射，实际切除量不变。叶轮沿固定刀轴分层粗铣。冷板使用预制圆角毛坯和独立四刀程序。

[5.3 六件实测及导轨对照](../../reports/workpieces-5.3/README.md) 提供各档网格的余量、缺料和测点数据。可在「打开 → STEP / STL 实体分层 CAM」为独立模型重新编程。该入口使用通用单刀径策略，内置案例另有按特征选取的多刀、切层和毛坯参数，两者结果可能不同。

重建模型后，在仓库根目录运行 `& H:/software/freecad/bin/python.exe -B cad/advanced/solid_cam.py` 重新生成五件的 cam.json，再构建应用。分层 CAM 方案带有几何指纹，模型变更后旧刀路不会自动套用。冷板需另用 plate_trial.py 重建。

## 在 AXIS 中回放冷板

1. 在「打开 → 打开仿真工程」中选择 [plate-trial.axis](models/plate/plate-trial.axis)。工程内嵌了预制板坯、目标网格、四把刀、装夹参数和独立编写的仿真程序。
2. 按播放观察 T1 Ø5.5 钻安装孔、T2 Ø7 钻进出水口、T3 Ø8 平底刀铣沉台和三层流道、T4 Ø3 平底刀铣密封槽。G54 在顶面中心。R8 外角已在板坯上预制。
3. 点击「全程校验」查看结果。可在副本中将 T4 直径改为 2.5，保持对照模型不变，再运行对比。重新打开原文件即可还原。

| 0.125 mm 网格回放 | 结果 |
| --- | --- |
| 正确刀具 | 41,134 段，模拟时长约 799 秒，无报警，两个夹爪接触，工件保持一个连通体 |
| 上表面高度对比 | 1,126,400 个采样点，过切超出 0.02 mm 的点为 0，欠切超出 0.05 mm 的点为 0 |
| 错刀对照 | 仅将 T4 换成 Ø2.5，检出 12,908 个欠切超差点，最大欠切约 1.8 mm |

[校验记录](models/plate/trial-check.json) 记录了两次回放。试切过程中未从目标模型复制切削面。为降低狭长三角面在槽肩处的投影误差，冷板 STL 从同一实体分区后重新离散。单件 STEP 保留连续的几何表面。网格采样无法覆盖采样点之间的所有误差。

## 验证及适用范围

**历史基线 · AXIS 5.2**　[六件停刀结果与余料测点](../../reports/workpieces-5.2/README.md) 记录了两轮独立回放。五件首序均有大量余料。旧版冷板在 0.11 mm 下有 1,100 个过切超差点，其中 1,092 个落在密封槽直边。5.7 重新离散同一设计，并改进竖壁采样与圆弧插补。默认 0.125 mm 和自动加密约 0.10547 mm 的两次回放均未检出超差列。

- 六个 FCStd 和六个 STEP 均已回读，每件为一个有效闭合实体。各目录的 check.json 包含实体内外取点、外形尺寸、体积、面数和网格检查。STL 均为单连通封闭网格，未检出自交。
- [AXIS 导入记录](axis-import.json) 使用本机 Rust 引擎读入六个 STL，对照毛坯采用圆柱 Ø146 × 39、Ø146 × 26、长方体 142 × 96 × 79、160 × 110 × 18、圆柱 Ø122 × 73、长方体 159 × 108 × 28。记录顺序与上表一致。
- 冷板有独立的四刀试切工程。其余五件在 AXIS 5.2 内置了首道试切程序，完成首序后仍有余料。上表面投影无法完整反映侧孔、倒扣、背面腔和叶片下方空间。
- 尺寸和材料外观为本套试件的设计假设。未做实物配合公差、受力、流体、动平衡及特定设备的工艺标定。试切程序仅供离线仿真，请勿下发实机。

## 在本机重建

以下命令在本目录的 PowerShell 中运行，会更新同名输出。若已有手工修改，请先另存。

```powershell
python -B build.py
python -B check_axis.py
python -B plate_trial.py
& H:/software/blender-5.2.1/blender.exe --background --factory-startup --python render.py -- overview 3000
```

[build.py](build.py) 调用 text2CAD 的 kernel-fixture，再由独立的 FreeCAD Python 进程执行 [finish.py](finish.py)。本机使用 FreeCAD 26.3 与 Blender 5.2.1。运行 python build.py --help 可查看工具路径选项。仅重建叶轮时运行 python -B build.py impeller。若保留原基体且只修改后续特征，可以运行 python -B build.py --finish-only impeller。

[check_axis.py](check_axis.py) 和 [plate_trial.py](plate_trial.py) 可用 --dll 指定本机 cnc_engine.dll。后者只适用本版冷板，修改几何后需要同步重编试切程序。[render.py](render.py) 使用本机微软雅黑和 DIN 字体渲染总览。
