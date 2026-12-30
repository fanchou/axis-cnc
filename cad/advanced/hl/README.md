# 余料补切的启发式学习

这是供 AXIS 编程 Agent 调用的离线模块。入口为 `python -m cad.advanced.hl` 或 `cad.advanced.hl.experiment.run`。保留 Flutter 原有补切流程，默认不加载任何学习结果。一次任务只向工程末端追加一个候选工序，原始工程始终只读。学习器只能调整已批准候选的优先级。装夹、材料、刀具、姿态权限、进给、公差和验收项由宿主冻结。

[叶轮过渡面与微刀空走试验](HUB.md) · [分段执行与批量补切](SEGMENTED.md) · [微刀闭环](MICRO.md) · [原始回归实测](REGRESSION.md) · [冻结的历史基线](baseline.json) · [候选接口](candidates.py) · [验收条件](evidence.py)

## 最短复现路径

以下命令从仓库根目录运行。需要 Python 3.11 以上、Rust 和可初始化 wgpu 的图形设备。Linux CI 使用 Mesa 软件 Vulkan。Windows 和 macOS 下将库路径替换为本次构建的 `cnc_engine.dll` 或 `libcnc_engine.dylib`。旧二进制缺少新增的审计字段和 `rest_scope`。每次指定新的输出目录。

```bash
cargo build --locked --release --lib --manifest-path native/Cargo.toml
LIB=native/target/release/libcnc_engine.so
python3 -m unittest discover -s cad/advanced/hl -t . -v
python3 -m cad.advanced.hl.fixture "$LIB"
python3 -m cad.advanced.hl.demo "$LIB" reports/hl-demo
python3 -m cad.advanced.hl.benchmark --lib "$LIB" --out reports/hl-11
```

`fixture` 验证两个规划器都能在独立转序和完整回放中实际去料。`demo` 在粗加工后的两个通槽上全枚举，再用单侧台阶做留出验证。它会生成真实工程、策略文件和逐次证据，可以继续运行下面的命令。

```bash
D=reports/hl-demo
python3 -m cad.advanced.hl learn "$D/rebuilt.json" "$D/slot-a" "$D/slot-b"
python3 -m cad.advanced.hl run "$LIB" "$D/baseline/parent.axis" "$D/baseline/manifest.json" "$D/check" --policy "$D/rebuilt.json"
python3 -m cad.advanced.hl compare --pair "$D/baseline" "$D/check"
python3 -m cad.advanced.hl review "$D/check" revise "请复核台阶根部余量"
```

## 接入自己的工程

1. 用 `python3 -m cad.advanced.hl prepare "$LIB" job.axis frozen.axis` 让原生引擎补齐兼容字段。它新建规范化工程并打印项目摘要。原工程的其他 UI 元数据留在原文件中。只处理可信工程和可信引擎。
2. 从宿主实际批准的刀具和动作生成 `manifest.json`。下面的示例只适用于 `demo` 的第一个通槽。替换 `project` 时使用上一步的摘要，换工件必须重新生成曲线和审批参数。`family` 应由母模型和拓扑归类，文件名、刀号与绝对位姿不作为学习特征。
3. 训练用 `split=train` 并把预算设到覆盖全部候选。对新族用 `holdout`，同一份工程和清单分别运行默认顺序和 `--policy <文件>`。每组对照传一个 `--pair`。日常离线建议用 `shadow`，同族新几何可复用，训练网格本身回退原顺序。`regression` 不参与学习。
4. 用 `python3 -m cad.advanced.hl run "$LIB" frozen.axis manifest.json reports/my-job`。任务记录写在 `run.json`，原始报告在 `base.json`，复算报告按候选摘要命名。每个候选包含预演细节、失败原因、工序起始行或适用指标。仅合格候选生成 `review.axis`。请在副本中复核。停止传入 `--policy` 就回到宿主顺序。
5. 人工复核可选 `accept`、`reject`、`revise`，以只写一次的 `review.json` 记录原因。接受前重新检查工程摘要。修改工艺必须重新冻结并回放。意见与模拟标签分存。校验和用于发现误改，不能替代受控存储或签名。

```json
{
  "project": "<prepare 输出的 SHA-256>",
  "family": "slot",
  "split": "train",
  "frame": "AXIS_FINAL_MM",
  "budget": 2,
  "timeout_s": 180,
  "probes": null,
  "recipes": [
    {"op":"rest_auto","mode":"fixed","tool":1,"step":0.25,"depth":0.5,"feed":380,"rpm":8200,"angle":0,"c":0,"directions":[0]},
    {"op":"route_plan","mode":"fixed","tool":2,"feed":180,"min_mm3":0.002,"split":1,
     "paths":[[[-1.99,-9,-0.99,0,0],[-1.99,9,-0.99,0,0]],[[0,-9,-0.99,0,0],[0,9,-0.99,0,0]],[[1.99,-9,-0.99,0,0],[1.99,9,-0.99,0,0]]]}
  ]
}
```

## 原生边界

- `rest_auto` 保留原有贪心求解。可选的 `hl_directions` 按索引取原有六方向的有序子集，禁止重复或越界。近零摆角时列表从竖直方向开始，其后为 25° 倾斜的 C、C+180、C+90、C−90，末尾为竖直 C+90。非零摆角时竖直方向插在第 3 位，倾斜角取输入值。`fixed` 只接受 A=C=0 且 `directions=[0]`，`indexed` 须显式许可。装配匹配有歧义时直接退出。
- `route_plan` 每次只送入一个候选。宿主提供的 `paths` 为曲线数组，刀位格式为 [X,Y,Z,A,C]，长度用 mm，角度用度。`fixed` 要求 A、C 为零，`simultaneous` 明确允许回转。曲线按原生路径规则处理，含现有转速和连接段约定。粗、细 IPW 分别从同一原始毛坯和 NC 重建。临时毛坯只用于预演。
- 父工序须有独立末行 M30 或 M2，并在末端安全退刀。`rest_scope` 读取原生解析后的运动、刀具和姿态。候选从原毛坯新进程加载整份 NC，执行 `inspect_all` 和追加范围的 `sweep_guard`。粗、细网格各核对自身结束时刻。进程异常或超时进入 `INCOMPLETE`。各次试算使用独立进程，未设置操作系统级内存配额。
- 标准样件回放使用内置 7 件和 `validation` 下 4 件。`baseline.json` 固定来自启发式功能接入前的原生报告。工程摘要、程序段数、综合判定、法向、扫掠与两档带外统计应一致，体积容差 0.00001 mm³，时间容差 0.001 s，挠度容差 0.001 μm。实际工艺改进也需要人工审查并显式更新基准。`--cases` 用于子集调试。
- 独立 STEP 检验需要额外资料。批量复验时使用 `--step-dir DIR`，目录内按工件名成对放置 `<key>.step` 和 `step_probes.py` 格式的 `<key>.json`。单件任务使用 `--probes FILE` 且清单 `probes` 填入 `replay.digest(json.loads(...))`。宿主须确认源 STEP 和最终坐标系。拒绝缺失、网格摘要不匹配、未覆盖面或未解测点。清单为 null 时仅评价原生离线验收项。

## 学习与停止条件

训练标签来自原生整件复算。特征取自材料、装夹、规格比例、余料可见性、已登记刀具和动作模板。`SIM_QUALIFIED` 计 4 分，`PROGRESS` 计 1 分，`NO_GAIN` 为 0，预演拒绝为 −1，`BLOCKED` 为 −2。同一特征在同一 STL 中只取最保守的一票。按 总分 ÷（票数 + 2）降序排列，最少两份不同网格，最多 256 条规则。这些权重是初始工程设定，不能覆盖硬性验收条件。未知特征、旧引擎或旧校验版本回退宿主顺序。相同分数保持原顺序。

训练枚举全部候选。其余运行在找到首个完整合格候选、证据不足、预算用尽或超时后停止。一次试算为一次外层候选预演，含有输出时的整件复算。方向数和内部路径尝试数另记。`KEEP_BASELINE` 表示原案已合格，`PROGRESS` 要求两档余料均减少且至少一类超差计数下降，`NO_SOLUTION` 仅说明给定预算内没找到方案。`BLOCKED` 与 `INCOMPLETE` 均不可放行。`compare` 的 `REVIEW` 仅表示配对试验中已合格项目未退化且总试算次数下降，仍需另看故障控制、历史回归和独立样本。没有自动发布、改写生产程序或连接实机的路径。
