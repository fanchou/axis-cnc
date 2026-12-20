<div align="center">

# ▲ AXIS CNC · 五轴数控铣削仿真与刀路校验平台

**Cross-Platform 5-Axis CNC Milling Simulator & Toolpath Metrology Studio**

*Rust 切削与碰撞内核 · wgpu GPU 零回读渲染（DX12/DXGI & Metal/IOSurface）· Flutter 3.50 桌面端*

[![CI](https://github.com/fanchou/axis-cnc/actions/workflows/ci.yml/badge.svg)](https://github.com/fanchou/axis-cnc/actions/workflows/ci.yml)
[![Platform](https://img.shields.io/badge/Platform-Windows%20x64%20%7C%20macOS%20Apple%20Silicon-0078D4?style=flat-square&logo=apple)](#快速开始)
[![Rust](https://img.shields.io/badge/Kernel-Rust%20%2B%20wgpu%2024-DEA584?style=flat-square&logo=rust)](#架构与性能工程)
[![Flutter](https://img.shields.io/badge/UI-Flutter%203.50%20%2B%20Dart%20FFI-02569B?style=flat-square&logo=flutter)](#快速开始)
[![License: MIT](https://img.shields.io/badge/License-MIT-22C55E?style=flat-square)](LICENSE)

<br/>

<img src="docs/images/ui-live-cutting.png" alt="AXIS V5-290 5-Axis Machining Center Live 5-Axis Cutting Simulation at 198 FPS" width="96%"/>

*实机截屏：AXIS V5-290 五轴加工中心全机数字孪生 · 实时五轴联动切削（A 30.04° / C 24.70°）+ 2× 实时超采样 —— **内核 1.6 ms · 整帧 2.4 ms · 198 FPS***

</div>

---

> [!WARNING]
> **安全与使用声明**：AXIS CNC 为离线仿真、刀路验证、余料/过切分析与教学研究工具，**不包含机床硬件控制接口，未针对任何特定 CNC 控制器或实机刚度标定**。请勿将内置示例、自动生成程序或校验报告直接用于实机生产或安全放行。

---

## ✨ 为什么选择 AXIS CNC？

市面上的商业五轴仿真软件往往昂贵且封闭，而开源项目通常只停留在“画线框刀路”的层面。**AXIS CNC** 从底层构建了一套完整的**实体去料 + 全装配避碰 + 三维公差带计量 + 工业级实时渲染**闭环：

- **🔩 完整五轴 V5-290 机床运动学与物理仿真**
  - 内置后立柱、X 滑座、Z 主轴箱、A/C 双转台摇篮（工作台 Ø290 mm）、8–16 位圆盘刀库、悬臂操作台、滑动防护门、冷却管与排屑机完整数字孪生。
  - 支持定轴 3+2 定位、连续五轴 RTCP 联动、双面翻面加工、10 步精细化 ATC 自动换刀动画与多工位夹具（四爪卡盘、虎钳、压板、粘接底板）。
- **🔪 高精度材料去除与全装配干涉联锁**
  - 原生支持平底立铣刀、球头刀、牛鼻刀、**锥度球刀（Taper）**与**加强阶梯刀柄（Shank）**，采用 O(1) 闭式轮廓扫掠、精确圆台碰撞包络与 64 点辛普森变截面欧拉-伯努利静挠度估算。
  - 实时监测主轴、刀柄、夹具、压板、底部支撑与机床行程碰撞，支持基于真实在制品毛坯（IPW）的空切提速与按切削负载自动降速预演。
- **📐 三维表面公差带计量与多视角检测**
  - Z 主网格、Z 细网格、X/Y 侧向（含 4× 局部加密窗口）及自适应加密统一按到 CAD 三角网格的三维最近表面距离公差带（默认余料 `0.05 mm` / 过切 `0.02 mm`）验收。
  - 支持任意轴向剖面视图、点对点测距、余料/过切热力图、独立 STEP 测点对照以及自动余料补切规划。
- **⚡ 极致全栈性能：全链路 GPU 零回读 + 零卡顿 Flutter UI**
  - **Windows（DX12 → D3D11 DXGI 共享纹理 + 共享 GPU Fence）**与 **macOS（Metal → IOSurface → `CVPixelBuffer`）** 均实现 **100% 显存内零回读直出**，彻底消灭 PCIe 像素拷回与二次上传。
  - 4× MSAA、2048×2048 实时阴影贴图、2× 实时超采样、4 轮静止抖动累积超采样与 384×216 局部画中画全部在 GPU 着色器中完成。
  - Flutter 端采用 `ValueNotifier` 细粒度局部刷新、`RepaintBoundary` 绘制隔离、静态 `TextPainter` 缓存与零分配 `LineSource`（加载 137 万行叶轮 G 代码 UI 线程零卡顿）。

---

## 🖼️ 界面与五轴复杂零件实测展示

### 示例库 · 从整块圆料到五轴成品

启动后默认播放 **十二叶整体涡轮盘**。在 **示例库** 中可选择四件从圆坯开始的完整工件，每件使用四把刀，完成三次自动换刀。

![十二叶整体涡轮盘实际去料结果](assets/samples/25.jpg)

这件铝合金转子先切背部轴颈，双侧夹爪翻面后再切正面轮毂、中心孔和八孔沉台。T4 球刀从外圆切出 12 条贯通流道，每条两次开粗、两次侧面精铣。详见 [双面加工与三维验收](docs/CHANGELOG.md#axis526)。

| 六瓣弧槽冠轮 | 跨肩螺旋轴 | 双波鼓形凸轮 |
| :---: | :---: | :---: |
| ![六瓣弧槽冠轮的实际去料结果](assets/samples/24.jpg) | ![跨肩螺旋轴的实际去料结果](assets/samples/22.jpg) | ![双波鼓形凸轮的实际去料结果](assets/samples/23.jpg) |
| 黄铜 · 六条曲线流道 | 黄铜 · 双头螺旋槽 | 铝合金 · 两条闭合波形槽 |

点击 **查看成品** 将程序执行至末尾，隐藏机床和刀具，可拖动观察实际余料。点击 **回到起点** 恢复毛坯，**A/C 轴观察** 可定位联动切削，**CAD 目标** 可单独查看设计。用 **一键综合验收** 复核几何、孔位和支撑。详见 [三件工件的复测记录](docs/CHANGELOG.md#axis525)。这组三件单独统计，沿用下方 11 件基准的公差设置。

### 复杂五轴零件库 · 一键切换 7 大工业级基准件
<p align="center">
  <img src="docs/images/ui-parts-library.png" alt="AXIS 5-Axis Complex Parts Library" width="96%"/>
</p>

### 10 步 ATC 自动换刀 + 384×216 刀柄交接画中画（178 FPS）
<p align="center">
  <img src="docs/images/hero-atc-inset.png" alt="AXIS V5-290 10-Step ATC Tool Change with 384x216 Detail Inset" width="96%"/>
</p>

### 工作室主界面 · 金黄铜玫瑰 CAD 目标与百万段刀路检视
<p align="center">
  <img src="docs/images/cad-brass-rose.png" alt="AXIS Studio UI - Sculpted Golden Brass Rose CAD Target" width="96%"/>
</p>

### 复杂五轴零件真实金属仿真终态画廊
| 分流式扭叶叶轮 (`impeller`) | 腹板式渐开线齿轮 (`gear`) |
| :---: | :---: |
| <img src="docs/images/part-impeller.png" alt="5-Axis Splitter Impeller" width="100%"/> | <img src="docs/images/part-gear.png" alt="Webbed Involute Gear" width="100%"/> |
| **闭槽圆柱凸轮 (`barrel`)** | **三支点轻量化摇臂 (`rocker`)** |
| <img src="docs/images/part-barrel.png" alt="Closed-Slot Barrel Cam" width="100%"/> | <img src="docs/images/part-rocker.png" alt="Lightweight 3-Point Rocker Arm" width="100%"/> |

---

## 🚀 架构与性能工程

```text
┌──────────────────────────────────────────────────────────────────────────────┐
│                        Flutter 3.50 Desktop UI (Dart)                        │
│  ValueNotifier 细粒度刷新 · RepaintBoundary 隔离 · 零分配 LineSource (1M+ 行)  │
│        ▲                                                   ▲                 │
│        │ Texture(mainId) / Texture(detailId)               │ FFI 元数据       │
├────────┼───────────────────────────────────────────────────┼─────────────────┤
│  Native Runner Texture Bridge                              │ Dart Worker     │
│  • Windows: C++ AxisTextureBridge (GpuSurfaceTexture/DXGI) │ Isolate         │
│  • macOS:   Swift AxisTextureBridge (FlutterTexture/IOSurface)               │
│        ▲ 零 CPU 像素拷贝 · 显存内直连合成器                  │                 │
├────────┼───────────────────────────────────────────────────▼─────────────────┤
│                   Rust Native Kernel (`cnc_engine` cdylib)                   │
│  • wgpu 24 (DX12 / Metal) · 4× MSAA · 2048² Shadow · GPU 2×/4-Round Resolve  │
│  • Rayon 多核并行五轴连续避碰规划 · 增量脏区网格重建 · 闭式刀具扫掠与计量       │
└──────────────────────────────────────────────────────────────────────────────┘
```

### 实测性能指标

| 场景 / 指标 | 优化前（CPU 回读 + 整树重建） | 优化后（GPU 零回读 + 局部刷新） | 提升 |
| :--- | ---: | ---: | :---: |
| 实机播放 + 2× 实时超采样 + 384×216 局部视口 | ~20–30 FPS | **178 – 191 FPS（整帧 0.8 ms / 内核 0.1 ms）** | **~8× – 10×** |
| 1920×1080 单帧渲染（Rust 原生端） | 3.16 ms + 10–15 ms Dart 拷回重传 | **1.54 ms（0 字节 PCIe 回读）** | **> 8× 端到端** |
| 加载 137 万行叶轮 NC 程序（UI 线程） | 400–700 ms 同步切分卡顿 | **< 15 ms（`LineSource` 偏移视图零分配）** | **> 30×** |
| 旋转视角 / 缩放 / 拖动时间轴根级 `setState` | 每帧整树重建 | **0 次根级 `setState`** | **零冗余重建** |

---

## 📊 11 件基准测试套件精度结果（AXIS 5.23.0）

全套件锁定 `0.05 mm` 余料 / `0.02 mm` 过切公差，**9/11 综合达标**，**4,512 个独立 CAD STEP 法向测点 100% 通过（0 超差 / 0 未解）**，全部静挠度峰值控制于 **`≤ 47.04 μm`**：

| 工件 | 综合判定 | STEP 测点超差/未解 (总点数) | 最大静挠度 (μm) | 模拟机时 (min) |
| :--- | :---: | :---: | ---: | ---: |
| 闭槽圆柱凸轮 (`barrel`) | ✅ 达标 | **0 / 0** (409) | 47.04 | 1,178.9 |
| 腹板式渐开线齿轮 (`gear`) | ✅ 达标 | **0 / 0** (691) | 47.04 | 1,125.4 |
| 三支点轻量化摇臂 (`rocker`) | ✅ 达标 | **0 / 0** (530) | 18.75 | 354.5 |
| 初绽 · 黄铜玫瑰 (`rose`) | ✅ 达标 | **0 / 0** (680) | 41.43 | 417.4 |
| 偏心球窝 (`bowl`) | ✅ 达标 | **0 / 0** (175) | 2.35 | 113.0 |
| 圆弧导向槽 (`saddle`) | ✅ 达标 | **0 / 0** (182) | 3.97 | 52.8 |
| 蛇形流道冷板 (`plate`) | ✅ 达标 | **0 / 0** (398) | 34.26 | 13.4 |
| 双面交叉槽 (`step`) | ✅ 达标 | **0 / 0** (308) | 2.55 | 3.4 |
| 多级沉孔座 (`seat`) | ✅ 达标 | **0 / 0** (278) | 1.72 | 10.9 |
| 双耳回转支座 (`yoke`) | ⚠️ 极微深角残料 | **0 / 0** (444) | 47.04 | 925.0 |
| 分流式扭叶叶轮 (`impeller`) | ⚠️ 极窄根角清角 | **0 / 0** (417) | 47.04 | 2,931.9 |

> 完整历史演进记录（v5.1 – v5.26）与技术细节请参阅 [docs/CHANGELOG.md](docs/CHANGELOG.md)。

---

## 🛠️ 快速开始

### 环境要求

- **Flutter**：`3.50.3`（最新 Stable Release，Dart `3.14+`）
- **Rust**：Stable 工具链（含 `cargo`、`rustfmt`、`clippy`）
- **Windows**：Visual Studio 2022（C++ 桌面开发组件）+ 支持 DirectX 12 的显卡驱动
- **macOS**：macOS 12.0+（推荐 Apple Silicon）、Xcode 15+
- **可选（STEP/实体自动生成刀路）**：安装 FreeCAD 并将 `AXIS_FREECAD_PYTHON` 指向其内置 Python 解释器

### 在 Windows 上构建与运行

```powershell
# 1. 拉取依赖
flutter pub get

# 2. 一键构建 Rust 内核 + Flutter Release 应用
.\build.ps1 -Run
# 或手动运行：
flutter run -d windows --release
```

### 在 macOS（Apple Silicon / Intel）上构建与运行

```bash
# 1. 拉取依赖并确保构建脚本可执行
flutter pub get
chmod +x macos/scripts/build_rust.sh

# 2. 构建并运行（Xcode Build Phase 会自动编译并打包 libcnc_engine.dylib）
flutter run -d macos --release

# 或构建独立 .app 发布包
flutter build macos --release
open build/macos/Build/Products/Release/cnc.app
```

---

## 🧪 测试与质量保证

项目配置了覆盖 **macOS (Apple Silicon Metal)** 与 **Windows (x64 DX12)** 的全自动 GitHub Actions CI/CD：

```bash
# Rust 格式、零警告 Clippy 与全量内核 + GPU 零回读测试
cargo fmt --manifest-path native/Cargo.toml --check
cargo clippy --manifest-path native/Cargo.toml --release --all-targets -- -D warnings
cargo test --manifest-path native/Cargo.toml --release -- --test-threads=3

# 单独运行 GPU 零回读与性能基准测试（Windows DX12 / macOS Metal IOSurface）
cargo test --manifest-path native/Cargo.toml --release gpu_zero_readback -- --nocapture

# Flutter 静态分析与全部 47 项 UI/仿真集成测试
flutter analyze lib test cad/advanced/verify_ui_test.dart
flutter test --no-pub
```

---

## 📂 仓库结构

```text
├── lib/                    # Flutter 3.50 桌面端 UI、状态管理、FFI 引擎桥与诊断面板
├── native/                 # Rust 切削内核、五轴运动学、避碰计量与 wgpu 零回读渲染器
│   └── src/gpu_present.rs  # Windows DX12/DXGI & macOS Metal/IOSurface 零回读直出
├── windows/                # Windows C++ Runner 与 AxisTextureBridge (GpuSurfaceTexture)
├── macos/                  # macOS Swift Runner、AxisTextureBridge (IOSurface) 与 Cargo 打包脚本
├── assets/                 # 内置示例工程与基础资源
├── cad/                    # 基准零件网格、工艺方案与 FreeCAD STEP/CAM 离线脚本
├── test/                   # Flutter Widget / 交互 / 剖面 / 装夹 / 补切测试套件
├── scripts/                # 跨平台原生 FFI + GPU 零回读端到端验证脚本
└── .github/workflows/      # macOS + Windows 自动化测试、性能验证与 Release 发布流水线
```

---

## 🤝 参与贡献与开源协议

欢迎提交 Issue、Feature Request 或 Pull Request（特别是新机床构型、Linux Vulkan/DMA-BUF 零回读支持、以及更多五轴刀路算法）！

本项目基于 **[MIT License](LICENSE)** 开源。
