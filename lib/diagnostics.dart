import 'dart:math' as math;
import 'dart:convert';
import 'package:material_ui/material_ui.dart';
import 'engine.dart';
import 'panels.dart';
import 'section.dart';
import 'rest.dart';

String outcome(String v) => switch (v) {
  'collision' => '干涉停机',
  'loose' => '装夹风险',
  'overload' => '负载预警',
  _ => '正常切削',
};
bool profileFailed(Json r) =>
    r['profile'] != null && r['profile']['within'] != r['profile']['points'];
bool solidFailed(Json r) => r['solid']?['passed'] == false;
bool localFailed(Json r) => r['adaptive']?['passed'] == false;
bool supportFailed(Json r) =>
    r['transfer']?['passed'] == false ||
    (r['support']['unsupported'] ?? 0) > 0 ||
    (r['support']['bodies'] ?? 1) > 1;
bool sideFailed(Json r) => r['lateral']?['passed'] == false;
bool boreFailed(Json r) =>
    (r['bores']?['deep'] ?? 0) > 0 || (r['bores']?['high'] ?? 0) > 0;
bool normalFailed(Json r) =>
    (r['normal']?['high'] ?? 0) > 0 || (r['normal']?['deep'] ?? 0) > 0;
bool normalIncomplete(Json r) =>
    r['normal'] != null &&
    (r['normal']['measured'] == 0 || r['normal']['unresolved'] > 0);
String verdict(Json r) {
  if (r['alarm'] != null) return '干涉停机';
  if (r['support']['bodies'] == 0) return '毛坯已清空';
  if (r['refine']?['alarm'] != null) return '加密复算干涉';
  if (r['solid']?['available'] == false) return '三维验收不可用';
  if (sideFailed(r) &&
      ((r['lateral']['x']['refined']?['deep'] ?? 0) > 0 ||
          (r['lateral']['y']['refined']?['deep'] ?? 0) > 0 ||
          (r['lateral']['x']['deep'] ?? 0) > 0 ||
          (r['lateral']['y']['deep'] ?? 0) > 0)) {
    return '侧向缺料超差';
  }
  if (localFailed(r) && (r['adaptive']['deep'] ?? 0) > 0) return '局部加密缺料超差';
  if (supportFailed(r)) {
    return r['transfer']?['passed'] == false ? '翻面装夹待复核' : '装夹待复核';
  }
  if (solidFailed(r)) return r['solid']['deep'] > 0 ? '三维缺料超差' : '三维余量超差';
  if (sideFailed(r)) return '侧向余量超差';
  if (localFailed(r)) return '局部加密余量超差';
  if (r['refine'] != null && solidFailed(r['refine'])) return '加密实体验收未通过';
  if (r['refine'] != null && profileFailed(r['refine'])) return '加密表面超差';
  if ((r['step']?['failed'] ?? 0) > 0) return 'STEP 测点超差';
  if (profileFailed(r)) return '上表面超差';
  if (normalFailed(r)) return '法向抽检超差';
  if (boreFailed(r)) return '孔壁测点超差';
  if ((r['bores']?['unresolved'] ?? 0) > 0 ||
      (r['bores']?['omitted'] ?? 0) > 0) {
    return '孔壁抽检待复核';
  }
  if (r['refine']?['support']?['bodies'] == 0 ||
      (r['refine']?['support']?['loose'] ?? 0) > 0) {
    return '复算装夹待复核';
  }
  if ((r['refine']?['peak_load'] ?? 0) > 1) return '复算负载超限';
  if (r['support']['loose'] > 0) return '装夹待复核';
  if (r['process']['ratio'] > 1) return '负载超限';
  if (normalIncomplete(r)) return '法向抽检待复核';
  if (r['qualified'] == false) return '综合验收未完成';
  if (r['qualified'] == true) return '综合抽检达标';
  if (r['lateral']?['passed'] == true && r['solid']?['passed'] == true) {
    return '三向网格达标';
  }
  return r['solid']?['passed'] == true ? '当前网格达标' : '未检出干涉';
}

Color verdictColor(Json r) =>
    r['alarm'] != null ||
        r['refine']?['alarm'] != null ||
        solidFailed(r) ||
        sideFailed(r) ||
        localFailed(r) ||
        (r['refine'] != null && solidFailed(r['refine'])) ||
        (r['refine'] != null && profileFailed(r['refine'])) ||
        (r['step']?['failed'] ?? 0) > 0 ||
        profileFailed(r) ||
        normalFailed(r) ||
        boreFailed(r) ||
        r['support']['bodies'] == 0
    ? danger
    : r['support']['loose'] > 0 ||
          normalIncomplete(r) ||
          supportFailed(r) ||
          r['qualified'] == false ||
          r['process']['ratio'] > 1 ||
          r['refine']?['support']?['bodies'] == 0 ||
          (r['refine']?['support']?['loose'] ?? 0) > 0 ||
          (r['refine']?['peak_load'] ?? 0) > 1
    ? amber
    : aqua;

class SampleLibrary extends StatefulWidget {
  final List cases;
  final Engine engine;
  final List workpieces;
  final bool showParts;
  const SampleLibrary(
    this.cases,
    this.engine, {
    this.workpieces = const [],
    this.showParts = false,
    super.key,
  });
  @override
  State<SampleLibrary> createState() => _SampleLibraryState();
}

class _SampleLibraryState extends State<SampleLibrary> {
  late int filter = widget.showParts && widget.workpieces.isNotEmpty ? 4 : 0;
  bool testing = false;
  bool optimized = true;
  List? results;
  String? error;
  Future<void> run() async {
    setState(() {
      testing = true;
      error = null;
    });
    try {
      final data = await widget.engine.command({'op': 'suite'});
      if (mounted) setState(() => results = data['cases']);
    } catch (e) {
      if (mounted) setState(() => error = e.toString());
    } finally {
      if (mounted) setState(() => testing = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    // Keep the engine's catalog IDs for commands and verification results.
    final order = [
      ...rotaryExampleIds.where((i) => i < widget.cases.length),
      for (int i = 0; i < widget.cases.length; i++)
        if (!rotaryExampleIds.contains(i)) i,
    ];
    final ids = [
      for (final i in order)
        if (filter == 0 ||
            (filter == 3
                ? (widget.cases[i][2] as String).startsWith('CAD')
                : (widget.cases[i][3] == 'clear') == (filter == 1)))
          i,
    ];
    final passed = results?.where((v) => v['ok'] == true).length;
    return PopScope(
      canPop: !testing,
      child: Dialog(
        backgroundColor: panel,
        shape: const RoundedRectangleBorder(),
        insetPadding: const EdgeInsets.all(26),
        child: SizedBox(
          width: 1080,
          height: 790,
          child: Column(
            children: [
              Padding(
                padding: const EdgeInsets.fromLTRB(20, 14, 12, 12),
                child: Row(
                  children: [
                    const Icon(
                      Icons.grid_view_rounded,
                      color: accent,
                      size: 22,
                    ),
                    const SizedBox(width: 10),
                    Text(
                      filter == 4 ? '复杂零件库' : '加工示例库',
                      style: label(size: 18, bold: true),
                    ),
                    const SizedBox(width: 14),
                    Text(
                      filter == 4
                          ? '${widget.workpieces.length} 件'
                          : '${widget.cases.length} 个案例',
                      style: label(color: muted),
                    ),
                    const Spacer(),
                    if (filter == 4) ...[
                      Text(
                        '优化工序',
                        style: label(color: optimized ? aqua : muted),
                      ),
                      Switch(
                        value: optimized,
                        activeThumbColor: aqua,
                        onChanged: (v) => setState(() => optimized = v),
                      ),
                    ],
                    if (filter != 4 && results != null)
                      Text(
                        '$passed / ${widget.cases.length} 符合预期',
                        style: label(
                          color: passed == widget.cases.length ? aqua : danger,
                          bold: true,
                        ),
                      ),
                    const SizedBox(width: 14),
                    if (filter != 4)
                      FilledButton.icon(
                        onPressed: testing ? null : run,
                        icon: const Icon(Icons.playlist_play, size: 19),
                        label: Text(testing ? '正在复算…' : '批量回归'),
                      ),
                    const SizedBox(width: 8),
                    IconButton(
                      onPressed: testing ? null : () => Navigator.pop(context),
                      icon: const Icon(Icons.close),
                    ),
                  ],
                ),
              ),
              if (testing) const LinearProgressIndicator(minHeight: 2),
              if (error != null) Text(error!, style: label(color: danger)),
              Padding(
                padding: const EdgeInsets.fromLTRB(20, 0, 20, 13),
                child: Row(
                  children: [
                    for (final (i, v) in [
                      '全部程序',
                      '加工工艺',
                      '故障与风险',
                      'CAD 试件',
                      if (widget.workpieces.isNotEmpty) '复杂零件',
                    ].indexed)
                      TextButton(
                        style: TextButton.styleFrom(
                          backgroundColor: i == filter
                              ? soft
                              : Colors.transparent,
                        ),
                        onPressed: testing
                            ? null
                            : () => setState(() => filter = i),
                        child: Text(
                          v,
                          style: label(
                            color: i == filter ? accent : muted,
                            bold: true,
                          ),
                        ),
                      ),
                    const Spacer(),
                    if (MediaQuery.sizeOf(context).width > 945)
                      Text(
                        filter == 4
                            ? '点击查看 CAD 目标，按空格播放去料，点击全程校验查看余料'
                            : results == null
                            ? filter == 3
                                  ? '包含设计模型和刀具库   /   验证后可查看加工偏差'
                                  : '点击打开程序   /   故障案例用于检查保护功能'
                            : '已逐件完成加工、回退、再执行和诊断比对',
                        style: label(color: muted),
                      ),
                  ],
                ),
              ),
              Expanded(
                child: filter == 4
                    ? WorkpieceGrid(
                        parts: widget.workpieces,
                        optimized: optimized,
                        onSelect: (index) => Navigator.pop(context, (
                          widget.cases.length + index,
                          !optimized,
                        )),
                      )
                    : LayoutBuilder(
                        builder: (context, box) {
                          final cad = filter == 3;
                          final cols = (box.maxWidth / (cad ? 320 : 248))
                              .floor()
                              .clamp(1, cad ? 3 : 4);
                          return GridView.builder(
                            padding: const EdgeInsets.fromLTRB(20, 0, 20, 20),
                            itemCount: ids.length,
                            gridDelegate:
                                SliverGridDelegateWithFixedCrossAxisCount(
                                  crossAxisCount: cols,
                                  crossAxisSpacing: 12,
                                  mainAxisSpacing: 12,
                                  mainAxisExtent: cad ? 299 : 208,
                                ),
                            itemBuilder: (_, k) {
                              final id = ids[k],
                                  entry = widget.cases[id],
                                  res = results?[id];
                              final expected = entry[3] as String;
                              String caption() {
                                if (res != null) {
                                  final status = res['ok'] ? '符合预期' : '结果异常';
                                  final detail = res['cad'] != null
                                      ? '${res['cad']['gauges']} 个测点'
                                      : outcome(res['actual']);
                                  return '$status · $detail';
                                }
                                if (id == bliskId) {
                                  return '双面 · 12 条流道 · 4 把刀';
                                }
                                if (rotaryExampleIds.contains(id)) {
                                  return '4 把刀 · 3 次换刀';
                                }
                                if (entry[2].toString().startsWith('CAD')) {
                                  return 'STEP 测点  /  多刀加工';
                                }
                                return '预期 · ${outcome(expected)}';
                              }

                              final tone = res == null
                                  ? expected == 'clear'
                                        ? muted
                                        : amber
                                  : res['ok']
                                  ? aqua
                                  : danger;
                              return controlTooltip(
                                message: res == null
                                    ? entry[4]
                                    : '${entry[4]}\n${res['segments']} 段  ·  ${numText(res['removed'], 2)} mm³  ·  ${numText(res['ms'])} ms',
                                child: Material(
                                  color: wash,
                                  child: InkWell(
                                    onTap: testing
                                        ? null
                                        : () => Navigator.pop(context, (
                                            id,
                                            false,
                                          )),
                                    child: Column(
                                      crossAxisAlignment:
                                          CrossAxisAlignment.start,
                                      children: [
                                        Stack(
                                          children: [
                                            Image.asset(
                                              'assets/samples/$id.jpg',
                                              width: double.infinity,
                                              height: cad ? 188 : 137,
                                              fit: BoxFit.cover,
                                            ),
                                            if (id >= 16 && id <= 20)
                                              Positioned(
                                                right: 8,
                                                top: 7,
                                                child: controlTooltip(
                                                  message:
                                                      '沿用相同刀路，换用错误刀具并自动校验偏差',
                                                  child: TextButton.icon(
                                                    icon: const Icon(
                                                      Icons
                                                          .compare_arrows_rounded,
                                                      size: 15,
                                                    ),
                                                    label: Text(
                                                      '错刀对照',
                                                      style: label(
                                                        color: amber,
                                                        bold: true,
                                                        size: 11,
                                                      ),
                                                    ),
                                                    style: TextButton.styleFrom(
                                                      backgroundColor: ground,
                                                      foregroundColor: amber,
                                                      minimumSize: const Size(
                                                        80,
                                                        28,
                                                      ),
                                                      padding:
                                                          const EdgeInsets.symmetric(
                                                            horizontal: 8,
                                                          ),
                                                    ),
                                                    onPressed: testing
                                                        ? null
                                                        : () => Navigator.pop(
                                                            context,
                                                            (id, true),
                                                          ),
                                                  ),
                                                ),
                                              ),
                                            Positioned(
                                              left: 9,
                                              top: 9,
                                              child: ColoredBox(
                                                color: ground,
                                                child: Padding(
                                                  padding:
                                                      const EdgeInsets.symmetric(
                                                        horizontal: 6,
                                                        vertical: 3,
                                                      ),
                                                  child: Text(
                                                    (id + 1).toString().padLeft(
                                                      2,
                                                      '0',
                                                    ),
                                                    style: label(
                                                      number: true,
                                                      bold: true,
                                                    ),
                                                  ),
                                                ),
                                              ),
                                            ),
                                          ],
                                        ),
                                        Padding(
                                          padding: const EdgeInsets.fromLTRB(
                                            12,
                                            9,
                                            10,
                                            0,
                                          ),
                                          child: Row(
                                            children: [
                                              Expanded(
                                                child: Text(
                                                  entry[1],
                                                  style: label(
                                                    bold: true,
                                                    size: 14,
                                                  ),
                                                  overflow:
                                                      TextOverflow.ellipsis,
                                                ),
                                              ),
                                              Text(
                                                entry[2],
                                                style: label(
                                                  size: 11,
                                                  color: muted,
                                                ),
                                              ),
                                            ],
                                          ),
                                        ),
                                        if (cad)
                                          Padding(
                                            padding: const EdgeInsets.fromLTRB(
                                              12,
                                              6,
                                              12,
                                              0,
                                            ),
                                            child: SizedBox(
                                              height: 34,
                                              child: Text(
                                                entry[4],
                                                maxLines: 2,
                                                overflow: TextOverflow.ellipsis,
                                                style: label(
                                                  size: 12,
                                                  color: muted,
                                                ).copyWith(height: 1.35),
                                              ),
                                            ),
                                          ),
                                        Padding(
                                          padding: const EdgeInsets.fromLTRB(
                                            12,
                                            8,
                                            10,
                                            0,
                                          ),
                                          child: Row(
                                            children: [
                                              Icon(
                                                res == null
                                                    ? Icons.circle_outlined
                                                    : res['ok']
                                                    ? Icons.check_circle_outline
                                                    : Icons.error_outline,
                                                size: 13,
                                                color: tone,
                                              ),
                                              const SizedBox(width: 5),
                                              Expanded(
                                                child: Text(
                                                  caption(),
                                                  maxLines: 1,
                                                  overflow:
                                                      TextOverflow.ellipsis,
                                                  style: label(
                                                    color: tone,
                                                    size: 11,
                                                  ),
                                                ),
                                              ),
                                              const Icon(
                                                Icons.arrow_outward,
                                                size: 15,
                                                color: muted,
                                              ),
                                            ],
                                          ),
                                        ),
                                      ],
                                    ),
                                  ),
                                ),
                              );
                            },
                          );
                        },
                      ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class WorkpieceGrid extends StatelessWidget {
  const WorkpieceGrid({
    super.key,
    required this.parts,
    required this.onSelect,
    required this.optimized,
  });
  final bool optimized;

  String operation(Json part) {
    if (!optimized) return part['operation'];
    return switch (part['key']) {
      'rocker' => '背面精铣 · 多层台阶与外壁清根',
      'rose' => '黄铜整料 · 双面球心补偿与花瓣交叉精修',
      'gear' => '双面键槽清角 · 精修渐开线、扇窗和腹板锥肩',
      'barrel' => '键槽贯通 · 多半径回转精修闭槽两侧',
      'yoke' => '横孔分度 · 耳座、筋板根部和斜面精修',
      'impeller' => '双面键槽 · 轮毂自动选刀 · 连续五轴清根',
      _ => part['operation'],
    };
  }

  final List parts;
  final ValueChanged<int> onSelect;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (_, box) {
      final cols = box.maxWidth >= 930
          ? 3
          : box.maxWidth >= 610
          ? 2
          : 1;
      final height = cols == 3
          ? ((box.maxHeight - 32) / 2).clamp(215.0, 325.0)
          : 267.0;
      return GridView.builder(
        padding: const EdgeInsets.fromLTRB(20, 0, 20, 20),
        itemCount: parts.length,
        gridDelegate: SliverGridDelegateWithFixedCrossAxisCount(
          crossAxisCount: cols,
          mainAxisExtent: height,
          mainAxisSpacing: 12,
          crossAxisSpacing: 12,
        ),
        itemBuilder: (_, i) {
          final p = parts[i] as Json;
          final complete = p['complete'] == true;
          return Material(
            color: wash,
            clipBehavior: Clip.antiAlias,
            borderRadius: BorderRadius.circular(6),
            child: InkWell(
              onTap: () => onSelect(i),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Expanded(
                    child: Stack(
                      fit: StackFit.expand,
                      children: [
                        ColoredBox(
                          color: p['key'] == 'rose'
                              ? const Color(0xff3e494e)
                              : const Color(0xffd2d4d6),
                          child: Image.asset(
                            'assets/samples/${p['key']}.jpg',
                            fit: BoxFit.contain,
                          ),
                        ),
                        Positioned(
                          top: 9,
                          left: 9,
                          child: DecoratedBox(
                            decoration: BoxDecoration(
                              color: ground,
                              borderRadius: BorderRadius.circular(3),
                            ),
                            child: Padding(
                              padding: const EdgeInsets.symmetric(
                                horizontal: 7,
                                vertical: 4,
                              ),
                              child: Text(
                                switch (p['key']) {
                                  'rose' => '整料双面铣削',
                                  'impeller' => '连续五轴精修',
                                  'yoke' => '90° 分度侧铣',
                                  'barrel' => 'C 轴回转铣槽',
                                  'plate' => '四刀联用',
                                  _ => '双面分层铣削',
                                },
                                style: label(
                                  color: complete ? aqua : ink,
                                  size: 11,
                                  bold: true,
                                ),
                              ),
                            ),
                          ),
                        ),
                      ],
                    ),
                  ),
                  Padding(
                    padding: const EdgeInsets.fromLTRB(13, 10, 12, 11),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        Row(
                          children: [
                            Expanded(
                              child: Text(
                                p['title'],
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: label(size: 14, bold: true),
                              ),
                            ),
                            Text(
                              '${p['dimensions']} mm',
                              style: label(
                                size: 12,
                                color: muted,
                                number: true,
                              ),
                            ),
                          ],
                        ),
                        const SizedBox(height: 4),
                        Text(
                          p['features'],
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: label(color: muted, size: 12),
                        ),
                        const SizedBox(height: 8),
                        Row(
                          children: [
                            const Icon(
                              Icons.play_circle_outline,
                              size: 15,
                              color: accent,
                            ),
                            const SizedBox(width: 5),
                            Expanded(
                              child: Text(
                                operation(p),
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: label(size: 12),
                              ),
                            ),
                            const Icon(
                              Icons.arrow_outward,
                              size: 16,
                              color: muted,
                            ),
                          ],
                        ),
                      ],
                    ),
                  ),
                ],
              ),
            ),
          );
        },
      );
    },
  );
}

class LoadPlot extends CustomPainter {
  final List points;
  final double? cursor;
  LoadPlot(this.points, [this.cursor]);
  @override
  void paint(Canvas c, Size s) {
    final p = Paint();
    final high =
        points.fold<double>(.1, (a, b) => math.max(a, (b as num).toDouble())) *
        1.12;
    for (int i = 0; i < 5; i++) {
      c.drawLine(
        Offset(0, s.height * i / 4),
        Offset(s.width, s.height * i / 4),
        p
          ..color = line
          ..strokeWidth = 1,
      );
    }
    final dx = s.width / points.length;
    for (int i = 0; i < points.length; i++) {
      final v = points[i] as num;
      c.drawRect(
        Rect.fromLTWH(
          i * dx,
          s.height * (1 - v / high),
          dx * .86,
          s.height * v / high,
        ),
        p..color = v > 1 ? danger : accent,
      );
    }
    if (high >= 1) {
      final y = s.height * (1 - 1 / high);
      c.drawLine(Offset(0, y), Offset(s.width, y), p..color = amber);
    }
    if (cursor != null) {
      c.drawLine(
        Offset(s.width * cursor!, 0),
        Offset(s.width * cursor!, s.height),
        p..color = ink,
      );
    }
  }

  @override
  bool shouldRepaint(LoadPlot old) =>
      points != old.points || cursor != old.cursor;
}

class SolidMap extends CustomPainter {
  final Json map;
  const SolidMap(this.map);
  @override
  void paint(Canvas canvas, Size size) {
    final data = base64Decode(map['values']);
    final int w = map['width'], h = map['height'];
    final scale = math.min(size.width / w, size.height / h);
    final dx = (size.width - scale * w) * .5;
    final paint = Paint()..isAntiAlias = false;
    for (int y = 0; y < h; y++) {
      for (int x = 0; x < w;) {
        final start = x, v = data[y * w + x++];
        while (x < w && data[y * w + x] == v) {
          x++;
        }
        if (v == 0) continue;
        paint.color = v & 8 != 0
            ? danger
            : v & 4 != 0
            ? amber
            : v & 2 != 0
            ? aqua.withValues(alpha: .68)
            : line;
        canvas.drawRect(
          Rect.fromLTRB(
            dx + start * scale,
            y * scale,
            dx + x * scale,
            (y + 1) * scale,
          ),
          paint,
        );
      }
    }
  }

  @override
  bool shouldRepaint(SolidMap old) => map != old.map;
}

bool flexWarning(Json report) {
  final um = report['process']?['flex_um'];
  final limit = report['profile']?['limits']?['left_mm'];
  return um is num && limit is num && um > limit * 1000;
}

class FeedPreview extends StatelessWidget {
  final Future<Json> proposal;
  const FeedPreview(this.proposal, {super.key});

  @override
  Widget build(BuildContext context) => FutureBuilder<Json>(
    future: proposal,
    builder: (context, snap) {
      final q = snap.data;
      return AlertDialog(
        scrollable: true,
        title: const Text('按负载降低进给'),
        content: SizedBox(
          width: 408,
          child: q == null
              ? (snap.hasError
                    ? Text(snap.error.toString(), style: label(color: amber))
                    : const Column(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          LinearProgressIndicator(),
                          SizedBox(height: 12),
                          Text('正在复算各段去料、挠度与机时…'),
                        ],
                      ))
              : Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Text(
                      "静挠度峰值  ${numText(q['before_um'], 2)} → ${numText(q['after_um'], 2)} μm",
                      style: label(color: aqua, size: 16, bold: true),
                    ),
                    const SizedBox(height: 10),
                    Text(
                      "预计机时  ${clockText(q['old_seconds'].toDouble())} → ${clockText(q['new_seconds'].toDouble())}",
                    ),
                    Text("从第 ${q['first']} 行起，降低 ${q['changed']} 行进给"),
                    Text("最低进给  ${numText(q['min_feed'], 3)} mm/min"),
                    const SizedBox(height: 12),
                    Text(
                      '按主网格去料量与悬臂模型估算。刀具、轴位和工件几何保持不变。过低的进给可能引起摩擦，仍需复核每齿进给、刀具刚度和实际工况。',
                      style: label(color: muted).copyWith(height: 1.5),
                    ),
                  ],
                ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context),
            child: const Text('取消'),
          ),
          if (q != null)
            FilledButton(
              onPressed: () => Navigator.pop(context, q),
              child: const Text('采用进给方案'),
            ),
        ],
      );
    },
  );
}

class ReportDialog extends StatelessWidget {
  final Job job;
  final Json result;
  final Future<Json> Function(Json)? readSection;
  final bool canUndoRest;
  const ReportDialog(
    this.job,
    this.result, {
    this.readSection,
    this.canUndoRest = false,
    super.key,
  });
  @override
  Widget build(BuildContext context) {
    final s = result['support'],
        material = result['material'],
        p = result['process'],
        alarm = result['alarm'],
        step = result['step'],
        solid = result['solid'],
        dev = result['deviation'],
        profile = result['profile'],
        refine = result['refine'],
        fine = refine?['profile'];
    final drive = job.setup['drive'];
    final normal = result['normal'];
    final lateral = result['lateral'];
    final bands = {
      'Z': result['surface_band'],
      'Z 细': refine?['surface_band'],
      'X': lateral?['x']?['surface_band'],
      'Y': lateral?['y']?['surface_band'],
    }..removeWhere((_, review) => review == null);
    final bores = result['bores'];
    final local = result['adaptive'],
        transfer = result['transfer'],
        rotary = result['rotary'];
    final access = solid?['access'];
    Widget block(String text, List<Widget> children) => Material(
      color: wash,
      child: Padding(
        padding: const EdgeInsets.symmetric(vertical: 12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(15, 0, 14, 10),
              child: Text(text, style: label(size: 14, bold: true)),
            ),
            ...children,
          ],
        ),
      ),
    );
    Widget sidePanel(String axis) {
      final Json cut = lateral[axis];
      return block(axis == 'x' ? '沿 X 轴 · YZ 截面' : '沿 Y 轴 · XZ 截面', [
        if (cut['map'] != null)
          SizedBox(
            height: 116,
            child: RepaintBoundary(
              child: CustomPaint(painter: SolidMap(cut['map'])),
            ),
          ),
        const SizedBox(height: 8),
        metric(
          '横向 / 竖向间距',
          '${numText(cut['step'][0], 4)} / ${numText(cut['step'][1], 4)} mm',
        ),
        metric(
          '残料 / 缺料',
          '${numText(cut['residual_mm3'], 3)} / ${numText(cut['missing_mm3'], 3)} mm³',
        ),
        metric(
          '余量 / 缺料超差列',
          '${cut['high']} / ${cut['deep']}',
          color: (cut['surface_band']?['passed'] ?? cut['passed'])
              ? aqua
              : danger,
        ),
        if (cut['refined'] case final Map fine when fine['rays'] > 0) ...[
          metric(
            '局部加密 ×${fine['factor']}',
            '${fine['rays']} 列 · ${numText(fine['step'][0], 4)} mm',
          ),
          metric(
            '局部余量 / 缺料超差',
            '${fine['high']} / ${fine['deep']} 列',
            color: (fine['band_passed'] ?? fine['passed']) ? aqua : danger,
          ),
          if (fine['outside'] case final List out)
            metric(
              '局部三维带外',
              '${out[0]} / ${out[1]} 列',
              color: (out[0] + out[1]) == 0 ? aqua : danger,
            ),
          for (final w in fine['windows'])
            metric(
              w['source'] == 'left_at' ? '余量区峰值' : '缺料区峰值',
              '+${numText(w['max_left'], 4)} / −${numText(w['max_over'], 4)} mm',
            ),
        ],
        for (final (key, title, field) in [
          ('left_at', '最大余量', 'max_left'),
          ('over_at', '最大缺料', 'max_over'),
        ])
          if (cut[key] != null)
            InkWell(
              onTap: () => Navigator.pop(context, 'lateral_${axis}_$key'),
              child: metric(
                '$title ↗',
                '${numText(cut[field], 4)} mm',
                color: accent,
              ),
            ),
      ]);
    }

    final left = Column(
      spacing: 12,
      children: [
        if (solid?['available'] == true && alarm == null && readSection != null)
          block('综合验收   /   终态复算', [
            if (result['qualified'] == null)
              FilledButton.icon(
                onPressed: () => Navigator.pop(context, 'inspect_all'),
                icon: const Icon(Icons.fact_check_outlined, size: 17),
                label: const Text('一键综合验收'),
              )
            else ...[
              metric('验收结果', verdict(result), color: verdictColor(result)),
              metric(
                '附加复算',
                '${numText((result['extra_ms'] ?? 0) / 1000, 1)} s',
              ),
              for (final issue in result['unavailable'] ?? [])
                Padding(
                  padding: const EdgeInsets.symmetric(
                    horizontal: 14,
                    vertical: 5,
                  ),
                  child: Text(issue['reason'], style: label(color: amber)),
                ),
            ],
            Padding(
              padding: const EdgeInsets.fromLTRB(15, 8, 15, 0),
              child: Text(
                '同时核对三向材料、全局和局部加密、法向测点、翻面支撑与负载。复杂零件可能需要数分钟。',
                style: label(color: muted).copyWith(height: 1.5),
              ),
            ),
          ]),
        if (result['routing'] case final Map route) ...[
          block('连续五轴扫掠', [
            if (route['sweep']['error'] case final String error)
              Padding(
                padding: const EdgeInsets.symmetric(horizontal: 15),
                child: Text(error, style: label(color: danger)),
              )
            else ...[
              metric('补切程序起点', '第 ${route['from_line']} 行'),
              metric(
                '检查运动段 / 未通过',
                '${route['sweep']['moves']} / ${route['sweep']['blocked']}',
                color: route['sweep']['passed'] ? aqua : danger,
              ),
              metric(
                '要求的 CAD 间隙',
                '${numText(route['sweep']['margin_mm'], 3)} mm',
              ),
              if (route['sweep']['first'] case final List f)
                metric(
                  '首处风险',
                  '第 ${f[0]} 行 · T${f[1]} · ${f[2]}',
                  color: danger,
                ),
              metric('补切实际去料', '${numText(route['removed'], 3)} mm³'),
              metric('A、C 同时变角并切削', '${route['joint_cuts']} 段'),
              metric('双轴联动去料', '${numText(route['joint_removed'], 4)} mm³'),
              if (job.engagedRun(route['peak'] as Json?) case final run?)
                TextButton.icon(
                  onPressed: () => Navigator.pop(context, run),
                  icon: const Icon(Icons.play_circle_outline, size: 17),
                  label: const Text('回放补切联动段'),
                ),
              Padding(
                padding: const EdgeInsets.fromLTRB(15, 8, 15, 0),
                child: Text(
                  '仅检查本次追加的补切段。刀刃、刀杆、刀柄和主轴包络与 CAD 三角面连续比对，装夹与余料另由仿真联锁检查。',
                  style: label(color: muted).copyWith(height: 1.5),
                ),
              ),
            ],
          ]),
          if (route['stages'] case final List stages)
            block('轮毂与叶面   /   自动选刀', [
              for (final stage in stages) ...[
                metric(
                  switch (stage['name']) {
                    'wall' => '轮毂深部',
                    'flank' => '叶片背面',
                    'pivot' => '变角清根',
                    'seam' => '叶根交线',
                    _ => '补切',
                  },
                  '选中 T${stage['selected']}',
                  color: aqua,
                ),
                for (final tool in stage['options']) ...[
                  metric(
                    'T${tool['tool']} · Ø${numText(tool['diameter'], 1)} 球刀',
                    '${numText(tool['removed'][0], 2)} / ${numText(tool['removed'][1], 2)} mm³',
                  ),
                  if (tool['tool'] == stage['selected'] &&
                      tool['tally']['interlock'] > 0)
                    metric(
                      '反向 / 拆段',
                      '${tool['tally']['reversed']} / ${tool['tally']['split']} 次',
                    ),
                ],
                const SizedBox(height: 7),
              ],
              Padding(
                padding: const EdgeInsets.symmetric(horizontal: 15),
                child: Text(
                  '离线试切记录，依次显示主网格和细网格的去料体积。按两者中的较小值选刀，去料相同时优先用时更短的刀具。',
                  style: label(color: muted).copyWith(height: 1.5),
                ),
              ),
            ]),
        ],
        if (bands.isNotEmpty)
          block('异常列三维复核', [
            for (final MapEntry(key: axis, value: band) in bands.entries) ...[
              metric(
                '$axis · 公差带内',
                "${band['inside'][0]} / ${band['inside'][1]}",
              ),
              metric(
                '$axis · 超出公差带',
                "${band['outside'][0]} / ${band['outside'][1]}",
                color: band['outside'][0] + band['outside'][1] > 0
                    ? danger
                    : aqua,
              ),
              if (band['unresolved'][0] + band['unresolved'][1] > 0)
                metric(
                  '$axis · 待确认',
                  "${band['unresolved'][0]} / ${band['unresolved'][1]}",
                  color: amber,
                ),
            ],
            Padding(
              padding: const EdgeInsets.fromLTRB(15, 8, 15, 0),
              child: Text(
                '逐段计算超差列与 CAD 三角网格的三维最近表面距离，按余料 / 缺料统计公差带外列数。综合验收以三维表面公差带为准，同时保留轴向列数与局部加密供定位排查。',
                style: label(color: muted).copyWith(height: 1.5),
              ),
            ),
          ]),
        if (local != null)
          block('局部加密   /   刀具扫掠重放', [
            metric(
              '细分间距',
              '${numText(local['step'][0], 5)} × ${numText(local['step'][1], 5)} mm',
            ),
            metric(
              '加密列数 / 面积',
              '${local['rays']}  /  ${numText(local['area_pct'], 1)} %',
            ),
            metric('已查重点区域', '${local['hot_checked']} / ${local['hot']}'),
            metric(
              '余量 / 缺料超差',
              "${local['high']} / ${local['deep']}",
              color: (local['band_passed'] ?? local['passed']) ? aqua : danger,
            ),
            if (local['outside'] case final List out)
              metric(
                '三维公差带外',
                '${out[0]} / ${out[1]}',
                color: (out[0] + out[1]) == 0 ? aqua : danger,
              ),
            metric('混合网格余量', '${numText(local['residual_mm3'], 4)} mm³'),
            for (final k in ['left', 'over'])
              if (local['${k}_at'] != null)
                InkWell(
                  onTap: () => Navigator.pop(context, 'adaptive_${k}_at'),
                  child: metric(
                    k == 'left' ? '最大余量  ↗' : '最大缺料  ↗',
                    '${numText(local['max_$k'], 5)} mm',
                    color: aqua,
                  ),
                ),
          ]),
        if (solid != null)
          block('三维几何验收   /   全深度材料对比', [
            if (solid['available'] != true)
              Padding(
                padding: const EdgeInsets.symmetric(horizontal: 15),
                child: Text(solid['reason'], style: label(color: amber)),
              )
            else ...[
              metric(
                '当前采样网格',
                alarm != null
                    ? '中途停机'
                    : solid['passed']
                    ? '公差内'
                    : '未通过',
                color: alarm == null && solid['passed'] ? aqua : danger,
              ),
              metric('目标去料覆盖率', '${numText(solid['coverage_pct'], 4)} %'),
              if (alarm == null &&
                  readSection != null &&
                  solid['high'] > 0 &&
                  solid['deep'] == 0)
                FilledButton.icon(
                  onPressed: () async {
                    final answer = await showDialog<Json>(
                      context: context,
                      barrierDismissible: false,
                      builder: (_) => RestDialog(
                        job: job,
                        solid: solid,
                        read: readSection!,
                      ),
                    );
                    if (context.mounted && answer != null) {
                      Navigator.pop(context, answer);
                    }
                  },
                  icon: const Icon(
                    Icons.precision_manufacturing_outlined,
                    size: 17,
                  ),
                  label: const Text('余料补切'),
                ),
              if (canUndoRest && job.info['feedAdjusted'] != true)
                OutlinedButton.icon(
                  onPressed: () => Navigator.pop(context, 'undo_rest'),
                  icon: const Icon(Icons.undo, size: 16),
                  label: const Text('撤销补切'),
                ),
              if (alarm == null && readSection != null)
                OutlinedButton.icon(
                  onPressed: () => showDialog<void>(
                    context: context,
                    builder: (_) => SectionDialog(
                      job: job,
                      solid: solid,
                      read: readSection!,
                    ),
                  ),
                  icon: const Icon(Icons.view_in_ar_outlined, size: 17),
                  label: const Text('实料剖面  ·  XZ / YZ'),
                ),
              metric(
                '多余材料',
                '${numText(solid['residual_mm3'], 3)} mm³',
                color: solid['high'] > 0 ? amber : aqua,
              ),
              metric(
                '缺失材料',
                '${numText(solid['missing_mm3'], 4)} mm³',
                color: solid['deep'] > 0 ? danger : aqua,
              ),
              if (solid['blank_shortfall_mm3'] > .0001)
                metric(
                  '其中毛坯原缺',
                  '${numText(solid['blank_shortfall_mm3'], 4)} mm³',
                ),
              if (solid['map'] != null) ...[
                const SizedBox(height: 9),
                SizedBox(
                  height: 159,
                  child: RepaintBoundary(
                    child: CustomPaint(painter: SolidMap(solid['map'])),
                  ),
                ),
                const SizedBox(height: 8),
                Row(
                  mainAxisAlignment: MainAxisAlignment.center,
                  children: [
                    for (final (c, name) in [
                      (aqua, '目标内'),
                      (amber, '余量超差'),
                      (danger, '缺料超差'),
                    ]) ...[
                      dot(c),
                      const SizedBox(width: 5),
                      Text(name, style: label(size: 11)),
                      const SizedBox(width: 12),
                    ],
                  ],
                ),
                const SizedBox(height: 6),
              ],
              metric('余量 / 缺料超差列', "${solid['high']} / ${solid['deep']}"),
              metric(
                '最大层数  设计 / 实际',
                "${solid['layers']} / ${solid['stock_layers']}",
              ),
              for (final (key, name, field) in [
                ('left_at', '单列最大余量', 'max_left'),
                ('over_at', '单列最大缺料', 'max_over'),
              ])
                if (solid[key] != null)
                  InkWell(
                    onTap: () => Navigator.pop(context, 'solid_$key'),
                    child: metric(
                      '$name ↗',
                      '${numText(solid[field], 4)} mm',
                      color: accent,
                    ),
                  ),
              Padding(
                padding: const EdgeInsets.fromLTRB(15, 7, 12, 2),
                child: Text(
                  '逐列累计 Z 向余量与缺料，限值分别为 ${numText(profile['limits']['left_mm'], 3)} / ${numText(profile['limits']['over_mm'], 3)} mm。竖壁边缘的单列差值可能达到整段壁高。点最大值可定位测量。覆盖率不代表公差合格。',
                  style: label(color: muted, size: 11).copyWith(height: 1.55),
                ),
              ),
            ],
          ]),
        if (access != null)
          block('残料位置   /   沿 Z 轴分类', [
            for (final (k, name) in [
              ('top_mm3', '目标顶面以上'),
              ('bottom_mm3', '目标底面以下'),
              ('open_mm3', '外轮廓及贯通区'),
            ])
              metric(name, '${numText(access[k], 3)} mm³'),
            InkWell(
              onTap: access['hidden_at'] == null
                  ? null
                  : () => Navigator.pop(context, 'hidden_at'),
              child: metric(
                access['hidden_at'] == null ? '轴向遮挡区' : '轴向遮挡区 ↗',
                '${numText(access['enclosed_mm3'], 3)} mm³',
                color: access['enclosed_mm3'] > 0 ? amber : aqua,
              ),
            ),
            Padding(
              padding: const EdgeInsets.fromLTRB(15, 8, 12, 0),
              child: Text(
                '遮挡区的上下方都有目标材料，直刀沿 Z 轴无法清理。其余位置仍受刀径、刀柄和夹具限制。',
                style: label(color: muted, size: 11).copyWith(height: 1.5),
              ),
            ),
          ]),
        if (normal != null)
          block('曲面法向抽检', [
            metric('初始 / 局部加密', '${normal['initial']} / ${normal['local']} 点'),
            metric('有效 / 其中陡壁', '${normal['measured']} / ${normal['side']} 点'),
            metric(
              '未能判定',
              '${normal['unresolved']} 点',
              color: normalIncomplete(result) ? amber : aqua,
            ),
            metric(
              '余量 / 缺料超差',
              '${normal['high']} / ${normal['deep']} 点',
              color: normalFailed(result) ? danger : aqua,
            ),
            for (final (key, title) in [('left', '最大法向余量'), ('over', '最大法向缺料')])
              if (normal[key] != null)
                InkWell(
                  onTap: () => Navigator.pop(context, 'normal_$key'),
                  child: metric(
                    '$title ↗',
                    '${numText((normal[key]['signed_mm'] as num).abs(), 4)} mm',
                    color: accent,
                  ),
                ),
            Padding(
              padding: const EdgeInsets.fromLTRB(15, 8, 12, 0),
              child: Text(
                '从目标三角面沿法向重放刀具扫掠，范围 ±${normal['range']} mm。大偏差点附近加密三次。超出范围、毛坯边界或刀尖轮廓无法判定的点单列统计。抽检不能替代完整验收。',
                style: label(color: muted, size: 11).copyWith(height: 1.5),
              ),
            ),
          ]),
        if (material != null)
          block('工件材质与质量估算', [
            metric('材质', material['name']),
            metric('密度', '${numText(material['density'], 3)} g/cm³'),
            metric('参考比切削力', '${dimensionText(material['kc'])} N/mm²'),
            metric('毛坯质量', '${numText(material['initial_g'], 2)} g'),
            metric('剩余质量', '${numText(material['remaining_g'], 2)} g'),
            metric('切屑质量', '${numText(material['chips_g'], 2)} g'),
          ]),
        block('行程与装夹', [
          metric(
            '仿真机型',
            drive['full_tilt'] == true ? 'V5-290L  ·  ±90°' : 'V5-290  ·  ±40°',
          ),
          if (s['fixture'] != null) metric('固定方式', s['fixture']),
          if ((s['fasteners'] ?? 0) > 0)
            metric(
              s['bonded'] == true ? '底板螺钉' : '夹爪固定座',
              '${s['fasteners']} 个',
            ),
          metric('校验至', clockText((result['time'] as num).toDouble())),
          metric('连通实体', '${s['bodies']} 件'),
          if (s['bonded'] == true)
            metric('粘接接触面积（理想）', '${numText(s['seated_mm2'], 2)} mm²')
          else
            metric('接触夹爪', '${s['jaw_contacts']} / ${s['jaws']}'),
          metric(
            s['bonded'] == true ? '无底面接触' : '缺少对向夹持',
            '${s['loose']} 件',
            color: s['loose'] > 0 ? amber : ink,
          ),
          metric('已切除', '${numText(result['removed'], 3)} mm³'),
          if (alarm != null)
            Padding(
              padding: const EdgeInsets.all(12),
              child: Text(
                "第 ${alarm['line']} 行  ${alarm['reason']}",
                style: label(color: danger),
              ),
            ),
        ]),
        if (bores != null && (bores['features'] as List).isNotEmpty)
          block('直孔抽检   /   三个截面', [
            metric('测量孔段', '${bores['features'].length}  ·  每截面 48 点'),
            metric(
              '余量 / 缺料超差',
              '${bores['high']} / ${bores['deep']} 点',
              color: boreFailed(result) ? danger : aqua,
            ),
            metric(
              '未解析测点 / 未测孔段',
              '${bores['unresolved']} / ${bores['omitted']}',
            ),
            ExpansionTile(
              title: Text('孔径与圆度估算', style: label(bold: true)),
              children: [
                for (final b in bores['features']) ...[
                  const Divider(),
                  metric(
                    'Ø${numText(b['nominal'], 3)} mm',
                    'X ${numText(b['xy'][0], 3)}   Y ${numText(b['xy'][1], 3)}',
                  ),
                  for (final sec in b['sections'])
                    metric(
                      'Z ${numText(sec['z'], 3)}',
                      'Ø${numText(sec['diameter'], 5)} mm',
                    ),
                  if (b['sections'].isNotEmpty) ...[
                    metric('径向峰谷差', '${numText(b['form_mm'], 5)} mm'),
                    metric('最大孔心偏移', '${numText(b['center_offset_mm'], 5)} mm'),
                  ],
                  if (b['unresolved'] > 0)
                    metric('未解析', '${b['unresolved']} 点', color: amber),
                ],
              ],
            ),
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 14),
              child: Text(
                '以刀具扫掠求取孔壁，按最小二乘法拟合。只抽检完整的竖直圆柱孔段。',
                style: label(color: muted),
              ),
            ),
          ]),
        if (transfer != null)
          block('翻面支撑   /   L${transfer['line']}', [
            metric(
              '翻面前接触',
              '${numText(transfer['before']['seated_mm2'], 2)} mm²',
            ),
            metric(
              '翻面后接触',
              '${numText(transfer['after']['seated_mm2'], 2)} mm²',
            ),
            metric('体积差', '${numText(transfer['delta_mm3'], 6)} mm³'),
            metric(
              '连通与支撑',
              transfer['passed'] ? '通过' : '待复核',
              color: transfer['passed'] ? aqua : amber,
            ),
          ]),
        if (rotary != null && rotary['moving'] != 0)
          block('刀轴运动', [
            if (rotary['a_range_deg'] case [final num lo, final num hi]) ...[
              metric('实切联动 · A 摆角', '${numText(lo, 2)}°–${numText(hi, 2)}°'),
              metric('实切联动 · C 累计', '${numText(rotary['c_travel_deg'], 2)}°'),
              metric(
                '实切联动时长',
                '${numText(rotary['engaged_segment_seconds'], 2)} s',
              ),
            ],
            metric('变角进给', '${rotary['moving']} 段'),
            metric('A / C 与直线轴同时进给', '${rotary['simultaneous']} 段'),
            if (rotary['engaged_segments'] != null) ...[
              metric('联动段内有去料', '${rotary['engaged_segments']} 段'),
              metric(
                '联动去料体积',
                '${numText(rotary['joint_removed_mm3'], 4)} mm³',
              ),
              if (rotary['peak'] != null)
                metric(
                  '联动单段最大去料',
                  '第 ${rotary['peak']['line']} 行  ·  ${numText(rotary['peak']['mm3'], 5)} mm³',
                ),
            ],
            if (job.engagedRun(rotary['peak'] as Json?) case final run?)
              TextButton.icon(
                icon: const Icon(Icons.play_circle_outline, size: 17),
                onPressed: () => Navigator.pop(context, run),
                label: const Text('回放最大去料所在的联动段'),
              ),
            metric('刀刃角度包络最大扩量', '${numText(rotary['wrap_mm'], 4)} mm'),
          ]),
        if (p['flex_tool'] != null && p['flex_tool'] != 0)
          block('切削力与静挠度估算', [
            metric(
              '最大静挠度',
              'T${p['flex_tool']}  ·  ${numText(p['flex_um'], 2)} μm',
              color: amber,
            ),
            if (flexWarning(result))
              Padding(
                padding: const EdgeInsets.symmetric(
                  horizontal: 15,
                  vertical: 6,
                ),
                child: Text(
                  '静挠度估值大于余量限值 ${numText(profile['limits']['left_mm'] * 1000, 1)} μm。请复核刀具伸出、实际刚度和进给。',
                  style: label(color: amber).copyWith(height: 1.5),
                ),
              ),
            if (canUndoRest && job.info['feedAdjusted'] == true)
              OutlinedButton.icon(
                onPressed: () => Navigator.pop(context, 'undo_rest'),
                icon: const Icon(Icons.undo, size: 16),
                label: const Text('撤销进给调整'),
              ),
            if (flexWarning(result) && alarm == null && readSection != null)
              FilledButton.icon(
                onPressed: () async {
                  final proposal = readSection!({
                    'op': 'feed_plan',
                    'limit_um': profile['limits']['left_mm'] * 1000.0,
                  });
                  final choice = await showDialog<Json>(
                    context: context,
                    barrierDismissible: false,
                    builder: (_) => FeedPreview(proposal),
                  );
                  if (context.mounted && choice != null) {
                    Navigator.pop(context, choice);
                  }
                },
                icon: const Icon(Icons.speed, size: 17),
                label: const Text('预演按负载降速'),
              ),
            metric('该段切向力', '${numText(p['flex_force_n'], 2)} N'),
            metric('总切削功', '${numText(p['energy_j'] / 1000, 2)} kJ'),
            TextButton(
              onPressed: () => Navigator.pop(context, 'flex'),
              child: Text("定位至第 ${p['flex_line']} 行"),
            ),
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 15),
              child: Text(
                '按刀具全径、伸出量和弹性模量 ${p['modulus_gpa']} GPa 的均匀悬臂估算。未计刀槽、夹持柔度、振动和热变形，未用于改变几何。',
                style: label(color: muted).copyWith(height: 1.5),
              ),
            ),
          ]),
        block('时间与刀具', [
          metric('切削段', clockText(p['cut'].toDouble())),
          metric('进给空走', clockText(p['air'].toDouble())),
          metric('快速移动', clockText(p['rapid'].toDouble())),
          for (final t in p['tools'])
            metric("T${t['id']} 去除量", '${numText(t['volume'] / 1000, 3)} cm³'),
        ]),
        if (step != null)
          block('STEP 实体复核', [
            metric(
              '截面测点通过',
              '${step["count"] - step["failed"]} / ${step["count"]}',
              color: step["failed"] == 0 ? aqua : danger,
            ),
            metric('通孔内测点', '${step["through"]}'),
            metric('实面最大 Z 偏差', '${numText(step["max_abs_mm"], 6)} mm'),
            metric('设计体积', '${numText(step["cad_mm3"], 3)} mm³'),
            metric('余料体积偏差', '${numText(step["delta_mm3"], 3)} mm³'),
            ExpansionTile(
              title: Text('查看测点及对应行号', style: label(bold: true)),
              children: [
                for (final q in step['samples'])
                  controlTooltip(
                    message:
                        'X ${numText(q["xy"][0], 4)}   Y ${numText(q["xy"][1], 4)}\n设计 Z  ${q["step_z"] == null ? "贯通" : numText(q["step_z"], 5)}    仿真 Z  ${q["cut_z"] == null ? "贯通" : numText(q["cut_z"], 5)}',
                    child: metric(
                      '${q["feature"]}  L${q["line"]}',
                      q['delta'] == null
                          ? (q['ok'] ? '贯通' : '孔形不符')
                          : '${numText(q["delta"], 6)} mm',
                      color: q['ok'] ? aqua : danger,
                    ),
                  ),
              ],
            ),
          ]),
        if (dev != null)
          block(alarm == null ? '目标上表面  /  Z 偏差' : '停机时上表面  /  未加工完', [
            if (profile != null) ...[
              metric(
                '公差带',
                '−${numText(profile['limits']['over_mm'], 4)}  ~  +${numText(profile['limits']['left_mm'], 4)} mm',
              ),
              metric('均方根', '${numText(profile['rms'], 5)} mm'),
              metric(
                '公差内采样点',
                "${profile['within']} / ${profile['points']}",
                color: profileFailed(result) ? amber : aqua,
              ),
              metric('过切 / 欠切超差点', "${profile['deep']} / ${profile['high']}"),
            ],
            metric('最大欠切', '${numText(dev[1], 4)} mm'),
            metric('最大过切', '${numText((dev[0] as num).abs(), 4)} mm'),
            for (final (field, name) in [
              ('left_at', '欠切点'),
              ('over_at', '过切点'),
            ])
              if (result[field] != null)
                InkWell(
                  onTap: () => Navigator.pop(context, field),
                  child: metric(
                    '$name ↗',
                    'X ${numText(result[field][0], 3)}   Y ${numText(result[field][1], 3)}',
                    color: accent,
                  ),
                ),
          ]),
      ],
    );
    final right = Column(
      spacing: 12,
      children: [
        block('主轴负载估算', [
          metric(
            '峰值占比',
            '${numText(p['ratio'] * 100, 1)} %',
            color: p['ratio'] > 1 ? danger : aqua,
          ),
          metric(
            '峰值功率 / 限值',
            '${numText(p['peak_kw'], 3)} / ${numText(drive['power_kw'], 2)} kW',
          ),
          metric(
            '峰值扭矩 / 限值',
            '${numText(p['peak_nm'], 3)} / ${numText(drive['torque_nm'], 2)} N·m',
          ),
          Padding(
            padding: const EdgeInsets.fromLTRB(15, 10, 15, 5),
            child: SizedBox(
              height: 68,
              child: CustomPaint(painter: LoadPlot(p['curve'])),
            ),
          ),
          if (p['line'] > 0)
            TextButton(
              onPressed: () => Navigator.pop(context, 'peak'),
              child: Text("定位负载峰值所在行   L${p['line']}   ↗"),
            ),
        ]),
        if (solid?['available'] == true &&
            alarm == null &&
            (job.info['custom'] != true ||
                job.info['part']?['key'] == 'plate')) ...[
          block('正交方向复核', [
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 15),
              child: Text(
                '沿 X、Y 分别从毛坯重放刀具扫掠，检查侧壁、横孔和倒扣。各方向独立计算，体积不能相加。临界位置需结合曲面法向复核。',
                style: label(size: 11, color: muted).copyWith(height: 1.55),
              ),
            ),
            if (lateral == null)
              TextButton.icon(
                onPressed: () => Navigator.pop(context, 'lateral'),
                icon: const Icon(Icons.view_in_ar_outlined),
                label: const Text('X / Y 侧向复算'),
              )
            else ...[
              metric('复算耗时', '${numText(lateral['ms'] / 1000, 2)} s'),
              metric(
                '侧向复核',
                lateral['passed'] ? '两向均在公差内' : '存在超差列',
                color: lateral['passed'] ? aqua : danger,
              ),
            ],
          ]),
          if (lateral != null) ...[sidePanel('x'), sidePanel('y')],
        ],
        block('网格收敛检查', [
          metric('原始间距', "${numText(job.setup['pitch'], 4)} mm"),
          if (refine != null) ...[
            metric('复算间距', '${numText(refine['fine'], 4)} mm'),
            metric('体积变化', '${numText(refine['delta'], 4)} mm³'),
            metric('相对变化', '${numText(refine['pct'], 5)} %'),
            metric('复算干涉', refine['alarm']?['reason'] ?? '未检出干涉'),
            if (refine['solid']?['available'] == true) ...[
              metric(
                '三维去料覆盖率',
                "${numText(refine['solid']['coverage_pct'], 4)} %",
              ),
              metric(
                '余量 / 缺料超差列',
                "${refine['solid']['high']} / ${refine['solid']['deep']}",
                color: solidFailed(refine) ? danger : aqua,
              ),
            ],
            if (refine['support'] != null)
              metric(
                '复算未对夹 / 峰值负载',
                "${refine['support']['loose']} 件  /  ${numText(refine['peak_load'] * 100, 1)} %",
              ),
            if (fine != null) ...[
              metric(
                'STL 重采样达标点',
                "${fine['within']} / ${fine['points']}",
                color: profileFailed(refine) ? danger : aqua,
              ),
              metric('复算最大过切', '${numText(fine['over'], 5)} mm'),
              metric('复算最大欠切', '${numText(fine['left'], 5)} mm'),
              metric('复算均方根', '${numText(fine['rms'], 5)} mm'),
            ] else if (dev != null)
              metric('原始 STL 未嵌入', '仅复算体积和干涉', color: amber),
          ] else
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 15, vertical: 5),
              child: Text(
                job.info['custom'] == true &&
                        job.info['part']?['key'] != 'plate'
                    ? '自定义毛坯需从原 STL 重新采样。'
                    : '按更小间距独立重算同一程序，比较去除体积与干涉。差异仅指网格敏感性。',
                style: label(color: muted),
              ),
            ),
          if ((job.info['custom'] != true ||
                  job.info['part']?['key'] == 'plate') &&
              refine == null &&
              alarm == null)
            TextButton.icon(
              onPressed: () => Navigator.pop(context, 'refine'),
              icon: const Icon(Icons.grid_4x4),
              label: const Text('加密复算'),
            ),
        ]),
      ],
    );
    return Dialog(
      insetPadding: const EdgeInsets.all(18),
      backgroundColor: panel,
      shape: const RoundedRectangleBorder(),
      child: SizedBox(
        width: 850,
        height: 705,
        child: Padding(
          padding: const EdgeInsets.all(20),
          child: Column(
            children: [
              Row(
                children: [
                  Expanded(
                    child: Text(
                      '校验报告   /   ${job.name}',
                      style: label(size: 17, bold: true),
                      overflow: TextOverflow.ellipsis,
                    ),
                  ),
                  Text(
                    verdict(result),
                    style: label(
                      color: verdictColor(result),
                      bold: true,
                      size: 14,
                    ),
                  ),
                  const SizedBox(width: 12),
                  IconButton(
                    onPressed: () => Navigator.pop(context),
                    icon: const Icon(Icons.close),
                  ),
                ],
              ),
              const SizedBox(height: 12),
              Expanded(
                child: SingleChildScrollView(
                  child: LayoutBuilder(
                    builder: (_, c) => c.maxWidth > 630
                        ? Row(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            spacing: 12,
                            children: [
                              Expanded(child: left),
                              Expanded(child: right),
                            ],
                          )
                        : Column(spacing: 12, children: [left, right]),
                  ),
                ),
              ),
              const SizedBox(height: 12),
              Row(
                children: [
                  Expanded(
                    child: Text(
                      '夹持仅检查几何接触，未计夹紧力。负载为区间估算。结果不能作为实机放行依据。',
                      style: label(color: muted, size: 11),
                    ),
                  ),
                  FilledButton.icon(
                    onPressed: () => Navigator.pop(context, 'export'),
                    icon: const Icon(Icons.download_outlined),
                    label: const Text('导出报告'),
                  ),
                ],
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class PointPanel extends StatelessWidget {
  final Json? point, base;
  final VoidCallback clear, input, close;
  final ValueChanged<int> locate;
  const PointPanel({
    super.key,
    this.point,
    this.base,
    required this.clear,
    required this.input,
    required this.close,
    required this.locate,
  });
  @override
  Widget build(BuildContext context) {
    final p = point, q = base;
    final dx = q == null || p == null ? 0.0 : p['xy'][0] - q['xy'][0];
    final dy = q == null || p == null ? 0.0 : p['xy'][1] - q['xy'][1];
    final dz = q?['z'] == null || p?['z'] == null ? null : p!['z'] - q!['z'];
    return Material(
      color: panel,
      child: Container(
        width: 247,
        decoration: BoxDecoration(border: Border.all(color: line)),
        padding: const EdgeInsets.only(bottom: 8),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Row(
              children: [
                const SizedBox(width: 12),
                const Icon(Icons.straighten, color: accent, size: 16),
                const SizedBox(width: 7),
                Expanded(
                  child: Text(
                    '测量  /  G54',
                    style: label(bold: true),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                  ),
                ),
                IconButton(
                  onPressed: clear,
                  tooltip: '清空测点',
                  icon: const Icon(Icons.refresh),
                ),
                IconButton(
                  onPressed: close,
                  tooltip: '退出测量',
                  icon: const Icon(Icons.close),
                ),
              ],
            ),
            if (p == null)
              Padding(
                padding: const EdgeInsets.all(12),
                child: Text(
                  '点选工件表面，或输入 XY 坐标。连续选取两点可测量顶面间距和高差。',
                  style: label(color: muted),
                ),
              )
            else ...[
              metric(
                q == null ? '测点 A' : '测点 B',
                '${numText(p['xy'][0], 3)}  ${numText(p['xy'][1], 3)}',
              ),
              metric(
                '扫掠顶面',
                p['z'] == null ? '已切穿' : '${numText(p['z'], 5)} mm',
                color: accent,
              ),
              metric(
                '网格顶面',
                p['grid_z'] == null ? '已切穿' : '${numText(p['grid_z'], 5)} mm',
              ),
              if (p['target'] != null)
                metric('目标采样', '${numText(p['target'], 5)} mm'),
              for (final (field, name) in [
                ('target_ranges', 'CAD 区间'),
                ('intervals', '实料区间'),
              ])
                if (p[field] != null) ...[
                  if (p[field].isEmpty) metric(name, '无材料'),
                  for (final (i, r) in (p[field] as List).take(4).indexed)
                    metric(
                      '$name ${i + 1}',
                      '${numText(r[0], 3)} ~ ${numText(r[1], 3)}',
                    ),
                  if (p[field].length > 4)
                    metric(name, '共 ${p[field].length} 层'),
                ],
              if (q != null) ...[
                metric(
                  '平面距离',
                  '${numText(math.sqrt(dx * dx + dy * dy), 4)} mm',
                ),
                if (dz != null) ...[
                  metric('高差', '${numText(dz, 4)} mm'),
                  metric(
                    '三维距离',
                    '${numText(math.sqrt(dx * dx + dy * dy + dz * dz), 4)} mm',
                  ),
                ],
              ],
              if (p['line'] > 0)
                TextButton(
                  onPressed: () => locate(p['line']),
                  child: Text("定位最后切削行  L${p['line']}"),
                ),
            ],
            TextButton.icon(
              onPressed: input,
              icon: const Icon(Icons.keyboard, size: 16),
              label: const Text('输入测点坐标'),
            ),
          ],
        ),
      ),
    );
  }
}
