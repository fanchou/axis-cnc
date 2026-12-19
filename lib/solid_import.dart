import 'dart:convert';
import 'dart:io';
import 'dart:math' as math;
import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart';
import 'engine.dart';
import 'panels.dart';
import 'workholding.dart';

/// The STEP/mesh process only emits a reference mesh and NC text. The Rust
/// worker validates and owns the independent blank, interpreter and inspection.
Future<File> _python() async {
  final env = Platform.environment;
  final bins = <String>[
    if (env['AXIS_FREECAD_PYTHON'] != null) env['AXIS_FREECAD_PYTHON']!,
    if (Platform.isMacOS) ...[
      '/Applications/FreeCAD.app/Contents/Resources/bin/python',
      '/Applications/FreeCAD.app/Contents/Resources/bin/python3',
      '${env['HOME'] ?? ''}/Applications/FreeCAD.app/Contents/Resources/bin/python',
    ],
    if (Platform.isWindows) ...[
      'H:/software/freecad/bin/python.exe',
      if (await Directory(env['ProgramFiles'] ?? r'C:\Program Files').exists())
        await for (final dir in Directory(
          env['ProgramFiles'] ?? r'C:\Program Files',
        ).list(followLinks: false))
          if (dir is Directory &&
              dir.uri.pathSegments.any(
                (s) => s.toLowerCase().startsWith('freecad'),
              ))
            '${dir.path}/bin/python.exe',
    ],
  ];
  for (final path in bins) {
    if (await File(path).exists()) return File(path);
  }
  throw '未找到 FreeCAD Python，请设置 AXIS_FREECAD_PYTHON 指向含 NumPy 和 Shapely 的解释器。';
}

Future<Job?> importSolid(
  BuildContext context,
  Engine engine,
  String path,
  String name,
  List<Json> materials,
) async {
  final exe = await _python();
  final dir = await Directory.systemTemp.createTemp('axis-cam-');
  try {
    final script = File('${dir.path}/solid_cam.py');
    await script.writeAsString(
      await rootBundle.loadString('cad/advanced/solid_cam.py'),
    );
    Future<Json> run(List<String> args, String output) async {
      final p = await Process.run(
        exe.path,
        ['-I', '-B', script.path, '--out', dir.path, ...args],
        stdoutEncoding: null,
        stderrEncoding: null,
        workingDirectory: dir.path,
      );
      if (p.exitCode != 0) {
        final error = File('${dir.path}/error.txt');
        if (await error.exists()) throw '生成中止 · ${await error.readAsString()}';
        final lines = utf8
            .decode(p.stderr as List<int>, allowMalformed: true)
            .trim()
            .split('\n');
        throw 'FreeCAD 处理失败 · ${lines.last}';
      }
      return jsonDecode(await File('${dir.path}/$output.json').readAsString())
          as Json;
    }

    final fit = await run(['--fit', path], 'fit');
    if (!context.mounted) return null;
    bool precise = preferPrecision(fit);
    bool polish = false;
    final options = await showDialog<(List<double>, String, bool)>(
      context: context,
      builder: (_) => SolidCamOptions(
        fit,
        name,
        materials,
        onPrecision: (v) => precise = v,
        onPolish: (v) => polish = v,
      ),
    );
    if (options == null) return null;
    final plan = await run([
      '--generate',
      ...options.$1.take(4).map((v) => v.toString()),
      if (options.$1[4] > 0) ...['--finish', options.$1[4].toString()],
      if (options.$3) '--boss-finish',
      if (precise) '--precision',
    ], 'cam');
    if (plan['sha256'] != fit['sha256']) throw '模型已变更，刀路失效';
    (plan['setup'] as Json)['material'] = options.$2;
    final info = await engine.command({
      'op': 'solid_cam',
      'path': '${dir.path}/model.stl',
      'code': plan['code'],
      'setup': plan['setup'],
      if (options.$1.length >= 8)
        'ball_finish': {
          'diameter': options.$1[5],
          'step': options.$1[6],
          'tilt': options.$1[7],
          if (options.$1.length == 11)
            'flow': {
              'lead': options.$1[8],
              'lean': options.$1[9],
              'max_tilt': options.$1[7],
              'scallop': options.$1[10],
            },
          'precision': precise,
          if (polish) 'polish': true,
        },
    });
    final finishLabel = options.$1.length < 8
        ? ''
        : polish
        ? ((info['code'] as String).contains('(RULED FINISH')
              ? '等截面纵向精修   ·   '
              : '曲面与正交精修   ·   ')
        : options.$1[7] == 0
        ? '固定刀轴球刀精修   ·   '
        : '连续变角球刀精修   ·   ';
    final roots = (plan['boss_finish'] as List?)?.length ?? 0;
    final skipped = (plan['boss_skipped'] as List?)?.length ?? 0;
    final rootLabel = options.$3
        ? '凸台精修 $roots 处${skipped == 0 ? "" : "，跳过 $skipped 处"}   ·   '
        : '';
    info['workpiecePass'] =
        '实体 CAM   ·   ${plan['layers'].length} 层   ·   ${info['flip'] == null ? "正面加工" : "背面 → 翻面 → 正面"}   ·   $rootLabel$finishLabel${precise ? "精密轮廓 · " : ""}等待三维验收';
    return Job(info, name);
  } finally {
    if (await dir.exists()) await dir.delete(recursive: true);
  }
}

bool preferPrecision(Json fit) =>
    fit['strategy'] != null && (fit['facets'] as num) <= 120000;

class SolidCamOptions extends StatefulWidget {
  final Json fit;
  final String name;
  final List<Json> materials;
  final ValueChanged<bool>? onPrecision;
  final ValueChanged<bool>? onPolish;
  const SolidCamOptions(
    this.fit,
    this.name,
    this.materials, {
    this.onPrecision,
    this.onPolish,
    super.key,
  });
  @override
  State<SolidCamOptions> createState() => _OptionsState();
}

class _OptionsState extends State<SolidCamOptions> {
  late final double h = (widget.fit['height'] as num).toDouble();
  late final Json? guide = widget.fit['strategy'] as Json?;
  late final values = guide == null
      ? <double>[h > 45 ? 10 : 6, 2, 0, .25, 0]
      : [
          for (final key in ['diameter', 'step', 'rear', 'pitch', 'finish'])
            (guide![key] as num).toDouble(),
        ];
  late bool precise = preferPrecision(widget.fit);
  late bool inclined =
      guide?['curved'] == true &&
      precise &&
      (widget.fit['width'] as num) * (widget.fit['depth'] as num) < 7200;
  int get bosses => widget.fit['boss_count'] as int? ?? 0;
  late bool formFinish = bosses > 0;
  bool guided = false;
  bool polish = false;
  final axisParams = <double>[5, 3, .008];
  late final ball = <double>[4, guide == null ? .32 : .2, 22];
  String material = 'aluminum';
  String? error;
  void confirm() {
    final [d, z, b, p, finish] = values;
    if (finish != 0 &&
        (finish >= d || finish < math.max(1, math.max(z, 4 * p)))) {
      setState(() => error = '清根刀须小于粗刀，且不小于 1 mm、最大切深和 4 倍网格间距。');
      return;
    }
    final fit = widget.fit;
    if (values.any((v) => !v.isFinite) ||
        d < 1 ||
        d > 25 ||
        z < .25 ||
        z > d ||
        b < 0 ||
        b >= h ||
        p < .025 ||
        p > 1 ||
        p * 4 > d ||
        (fit['width'] / p).ceil() * (fit['depth'] / p).ceil() > 1600000) {
      setState(() => error = '检查参数范围、刀径 ≥ 4 倍间距，网格最多 160 万列。');
      return;
    }
    if (inclined) {
      final [diameter, step, tilt] = ball;
      if (ball.any((v) => !v.isFinite) ||
          diameter < math.max(1, 4 * p) ||
          diameter > 16 ||
          step < .05 ||
          step > diameter / 2 ||
          tilt < 0 ||
          tilt > 35) {
        setState(
          () => error =
              '球刀直径为 1–16 mm 且至少为间距的 4 倍。行距为 0.05 mm 至球刀半径，摆角上限为 0–35°。',
        );
        return;
      }
    }
    if (inclined &&
        guided &&
        (axisParams.any((d) => !d.isFinite) ||
            axisParams[0].abs() > 20 ||
            axisParams[1].abs() > 20 ||
            axisParams[2] < .0005 ||
            axisParams[2] > .2)) {
      setState(() => error = '前倾和侧倾限 ±20°，目标残高限 0.0005–0.2 mm。');
      return;
    }
    widget.onPolish?.call(polish && inclined && precise);
    Navigator.pop(context, (
      [...values, if (inclined) ...ball, if (inclined && guided) ...axisParams],
      material,
      formFinish,
    ));
  }

  @override
  Widget build(BuildContext context) {
    final fit = widget.fit;
    final xy = fit['round']
        ? 'Ø${numText(fit['width'], 3)}'
        : '${numText(fit['width'], 3)} × ${numText(fit['depth'], 3)}';
    return AlertDialog(
      title: const Text('实体分层 CAM'),
      content: SizedBox(
        width: 506,
        child: SingleChildScrollView(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(widget.name, style: label(size: 16, bold: true)),
              const SizedBox(height: 10),
              Text(
                '毛坯   $xy × ${numText(h, 3)} mm     ·     ${fit['facets']} 个三角面',
                style: label(color: aqua),
              ),
              if (guide != null) ...[
                const SizedBox(height: 12),
                Container(
                  padding: const EdgeInsets.all(12),
                  color: wash,
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        '特征建议   ·   ${guide!['bores']} 组圆孔   ·   正面 ${guide!['front_levels'].length} 层   ·   背面 ${guide!['back_levels'].length} 层',
                        style: label(color: aqua, bold: true),
                      ),
                      const SizedBox(height: 6),
                      Text(
                        '${guide!['bore_min'] == null ? "" : "最小内径 Ø${dimensionText(guide!['bore_min'])} mm。"}${guide!['curved'] == true ? "检测到斜面或曲面。" : ""}已预填建议参数，可按实际刀具和翻面承托情况修改。',
                        style: label(color: muted).copyWith(height: 1.5),
                      ),
                      if (guide!['narrow'] == true)
                        Text('最小孔径小于当前建议刀具的可达范围。', style: label(color: amber)),
                    ],
                  ),
                ),
              ],
              const SizedBox(height: 20),
              if (widget.materials.isNotEmpty) ...[
                materialDropdown(
                  widget.materials,
                  material,
                  (p) => setState(() => material = p['id']),
                ),
                const SizedBox(height: 16),
              ],
              Wrap(
                spacing: 14,
                runSpacing: 14,
                children: [
                  for (final (i, title) in [
                    '平底刀直径  1–25',
                    '每层最大切深  ≥ 0.25',
                    '背面深度  0 为单面',
                    '网格间距  0.025–1',
                    '清根刀直径  0 为关闭',
                  ].indexed)
                    SizedBox(
                      width: 232,
                      child: TextFormField(
                        initialValue: values[i].toString(),
                        decoration: InputDecoration(
                          labelText: title,
                          suffixText: 'mm',
                          border: const OutlineInputBorder(),
                        ),
                        onChanged: (v) =>
                            values[i] = double.tryParse(v) ?? double.nan,
                      ),
                    ),
                ],
              ),
              const SizedBox(height: 10),
              if (guide != null)
                SwitchListTile(
                  contentPadding: EdgeInsets.zero,
                  activeThumbColor: aqua,
                  title: Text('精密轮廓', style: label(size: 14, bold: true)),
                  subtitle: Text(
                    '收紧轮廓偏置和球刀接触间隙。刀路过长时可关闭。',
                    style: label(size: 12, color: muted),
                  ),
                  value: precise,
                  onChanged: (v) {
                    setState(() {
                      precise = v;
                      if (!v) polish = false;
                    });
                    widget.onPrecision?.call(v);
                  },
                ),
              if (bosses > 0)
                SwitchListTile(
                  contentPadding: EdgeInsets.zero,
                  activeThumbColor: aqua,
                  title: Text('45° 凸台根部精修', style: label(size: 14, bold: true)),
                  subtitle: Text(
                    '识别到 $bosses 处圆形凸台。平底刀精铣外壁，再换 90° 成形刀修根和匹配的上沿。整圈受阻或刀径与网格不匹配时跳过。',
                    style: label(size: 12, color: muted),
                  ),
                  value: formFinish,
                  onChanged: (v) => setState(() => formFinish = v),
                ),
              SwitchListTile(
                contentPadding: EdgeInsets.zero,
                activeThumbColor: aqua,
                title: Text('球刀曲面精修', style: label(size: 14, bold: true)),
                subtitle: Text(
                  '在正面分层铣削后追加球头刀扫面',
                  style: label(size: 12, color: muted),
                ),
                value: inclined,
                onChanged: (v) => setState(() {
                  inclined = v;
                  error = null;
                }),
              ),
              if (inclined) ...[
                const SizedBox(height: 10),
                Wrap(
                  spacing: 10,
                  runSpacing: 12,
                  children: [
                    for (final (i, title) in ['球刀直径', '精修行距', '最大摆角'].indexed)
                      SizedBox(
                        width: 150,
                        child: TextFormField(
                          initialValue: ball[i].toString(),
                          decoration: InputDecoration(
                            labelText: title,
                            suffixText: i == 2 ? '°' : 'mm',
                            border: const OutlineInputBorder(),
                          ),
                          onChanged: (v) =>
                              ball[i] = double.tryParse(v) ?? double.nan,
                        ),
                      ),
                  ],
                ),
                SwitchListTile(
                  contentPadding: EdgeInsets.zero,
                  title: Text('随形刀轴与残高控制', style: label(size: 14, bold: true)),
                  activeThumbColor: aqua,
                  value: guided,
                  onChanged: (v) => setState(() {
                    guided = v;
                    error = null;
                  }),
                ),
                SwitchListTile(
                  contentPadding: EdgeInsets.zero,
                  activeThumbColor: aqua,
                  title: Text('按几何自动精修', style: label(size: 14, bold: true)),
                  subtitle: Text(
                    '贯通等截面沿长边走刀。其他曲面及随形刀轴在主刀路后追加 0.05 mm 正交扫面，最多 30 万个候选点。开启后使用精密轮廓，加工时间会增加。',
                    style: label(size: 12, color: muted),
                  ),
                  value: polish,
                  onChanged: (v) {
                    setState(() {
                      polish = v;
                      if (v) precise = true;
                      error = null;
                    });
                    if (v) widget.onPrecision?.call(true);
                  },
                ),
                if (guided)
                  Wrap(
                    spacing: 10,
                    runSpacing: 12,
                    children: [
                      for (final (i, title) in ['前倾角', '侧倾角', '目标残高'].indexed)
                        SizedBox(
                          width: 150,
                          child: TextFormField(
                            initialValue: axisParams[i].toString(),
                            decoration: InputDecoration(
                              labelText: title,
                              suffixText: i == 2 ? 'mm' : '°',
                              border: const OutlineInputBorder(),
                            ),
                            onChanged: (s) => axisParams[i] =
                                double.tryParse(s) ?? double.nan,
                          ),
                        ),
                    ],
                  ),
                if (guided)
                  Text(
                    '球刀沿包络法向平滑变角。按平面理论残高限制行距，曲面实际余量以验收为准。',
                    style: label(color: muted),
                  ),
                const SizedBox(height: 12),
                Text(
                  '刀轴随曲面坡度改变。摆角填 0 时保持竖直。只处理正面可见的曲面，受阻处会减小摆角或分段退刀。生成后请检查干涉、刀具伸出量和三向偏差。',
                  style: label(color: aqua).copyWith(height: 1.5),
                ),
              ],
              const SizedBox(height: 15),
              Text(
                '顶面中心为原点。选择背面深度时先铣背面，停机后绕 X 翻面。开启清根后，每面先用粗刀逐层加工，再用小刀清理粗刀扫掠范围以外的材料。',
                style: label(color: muted).copyWith(height: 1.6),
              ),
              const SizedBox(height: 8),
              Text(
                '采用理想粘接底板和自动估算的刀具伸出量。侧孔、倒扣和窄槽可能留料，需全程校验。仅用于离线仿真。',
                style: label(color: amber).copyWith(height: 1.6),
              ),
              if (values[0] > 0 && h / math.max(1, values[0]) > 7)
                Text('深腔长刀需另行校核刚度与振动。', style: label(color: amber)),
              if (error != null) Text(error!, style: label(color: danger)),
            ],
          ),
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: const Text('取消'),
        ),
        FilledButton(onPressed: confirm, child: const Text('生成刀路并载入')),
      ],
    );
  }
}
