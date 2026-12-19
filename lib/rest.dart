import 'dart:math' as math;
import 'package:material_ui/material_ui.dart';
import 'diagnostics.dart' show SolidMap;
import 'engine.dart';
import 'panels.dart';

/// A plan is a temporary proposal. Only an explicit acceptance returns it
/// to the simulator. Editing any field invalidates both the figures and NC.
class RestDialog extends StatefulWidget {
  const RestDialog({
    super.key,
    required this.job,
    required this.solid,
    required this.read,
    this.autoPreview = false,
  });
  final Job job;
  final Json solid;
  final bool autoPreview;
  final Future<Json> Function(Json) read;
  @override
  State<RestDialog> createState() => _RestDialogState();
}

class _RestDialogState extends State<RestDialog> {
  // Replayed against the original CAD and starting NC in plan_axis511.py.
  // The current stock still has to pass a fresh preview after every edit.
  static const examples = <String, Map<String, num>>{
    'impeller': {
      'diameter': 2.7,
      'flute': 35,
      'length': 44,
      'holder': 22,
      'step': .6,
      'depth': .8,
      'angle': 22,
      'c': 60,
    },
    'yoke': {
      'diameter': 5,
      'flute': 65,
      'length': 78,
      'holder': 18,
      'step': .35,
      'depth': 1.6,
      'angle': 0,
      'c': 90,
    },
    'rocker': {
      'diameter': 2,
      'flute': 26,
      'length': 34,
      'holder': 18,
      'step': .23,
      'depth': .85,
      'angle': 20,
      'c': 90,
    },
    'gear': {
      'diameter': 2,
      'flute': 27,
      'length': 34,
      'holder': 18,
      'step': .35,
      'depth': .8,
      'angle': 20,
      'c': 0,
    },
    'barrel': {
      'diameter': 3,
      'flute': 70,
      'length': 80,
      'holder': 18,
      'step': .48,
      'depth': 1.2,
      'angle': 35,
      'c': 120,
    },
  };
  final fields = <String, TextEditingController>{};
  Json? plan;
  bool waiting = false;
  bool multi = false;
  bool guided = false;
  static const defaults = {
    'lead': 5.0,
    'lean': 3.0,
    'max_tilt': 35.0,
    'scallop': .008,
  };
  late bool refine;
  bool get canRefine =>
      widget.job.info['custom'] != true &&
      (widget.job.setup['pitch'] as num? ?? 0) > .0265;
  String? error;
  List<Json> get balls => (widget.job.setup['tools'] as List)
      .cast<Json>()
      .where((v) => v['ball'] == true)
      .toList();
  static const names = {
    'diameter': '直径 mm',
    'flute': '刃长 mm',
    'length': '伸出 mm',
    'holder': '夹头直径 mm',
    'step': '行距 mm',
    'depth': '分层 mm',
    'feed': '进给 mm/min',
    'rpm': '转速 r/min',
    'lead': '前倾角 °',
    'lean': '侧倾角 °',
    'max_tilt': '最大摆角 °',
    'scallop': '目标残高 mm',
    'angle': 'A 摆角 °',
    'c': 'C 转角 °',
  };
  @override
  void initState() {
    super.initState();
    final setup = widget.job.setup;
    refine = canRefine;
    final h = (setup['height'] as num).toDouble();
    final b = balls.lastOrNull;
    final dia = b?['diameter'] ?? (h > 50 ? 6 : 4);
    final initial = <String, num>{
      ...defaults,
      'diameter': dia,
      'flute': b?['flute'] ?? h + 1,
      'length': b?['length'] ?? h + 9,
      'holder': b?['holder'] ?? 18,
      'step': math.min(.32, dia * .15),
      'depth': math.min(.8, dia * .3),
      'feed': 380,
      'rpm': 8200,
      'angle': 0,
      'c': 0,
      ...?examples[widget.job.info['part']?['key']],
    };
    for (final item in initial.entries) {
      fields[item.key] = TextEditingController(text: dimensionText(item.value));
    }
    if (widget.autoPreview) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) preview();
      });
    }
  }

  @override
  void dispose() {
    for (final c in fields.values) {
      c.dispose();
    }
    super.dispose();
  }

  void edit([String? _]) {
    if (plan != null || error != null) {
      setState(() {
        plan = null;
        error = null;
      });
    }
  }

  void tool(Json t) {
    for (final k in ['diameter', 'flute', 'length', 'holder']) {
      fields[k]!.text = dimensionText(t[k]);
    }
    edit();
  }

  Future<void> preview() async {
    if (waiting) return;
    final request = <String, dynamic>{
      'op': multi ? 'rest_auto' : 'rest_plan',
      'refine': refine || multi || guided,
      if (guided) 'flow': <String, dynamic>{},
    };
    for (final item in fields.entries) {
      if (defaults.containsKey(item.key) && !guided) continue;
      final x = double.tryParse(item.value.text.trim());
      if (x == null || !x.isFinite) {
        setState(() => error = '请检查${names[item.key]}');
        return;
      }
      if (defaults.containsKey(item.key)) {
        request['flow'][item.key] = x;
      } else {
        request[item.key] = x;
      }
    }
    FocusScope.of(context).unfocus();
    setState(() {
      waiting = true;
      plan = null;
      error = null;
    });
    try {
      final result = await widget.read(request);
      if (mounted) setState(() => plan = result);
    } catch (e) {
      if (mounted) {
        setState(() => error = e.toString().replaceFirst('Exception: ', ''));
      }
    } finally {
      if (mounted) setState(() => waiting = false);
    }
  }

  Widget field(String key) => Expanded(
    child: TextField(
      key: ValueKey('rest-$key'),
      controller: fields[key],
      enabled: !waiting,
      keyboardType: const TextInputType.numberWithOptions(
        decimal: true,
        signed: true,
      ),
      style: label(size: 15, number: true),
      onChanged: edit,
      decoration: InputDecoration(
        labelText: names[key],
        floatingLabelBehavior: FloatingLabelBehavior.always,
        labelStyle: label(size: 14, color: muted),
        isDense: true,
        filled: true,
        fillColor: ground,
        contentPadding: const EdgeInsets.symmetric(
          vertical: 14,
          horizontal: 12,
        ),
        border: const OutlineInputBorder(),
        enabledBorder: const OutlineInputBorder(
          borderSide: BorderSide(color: line),
        ),
      ),
    ),
  );
  Widget pair(String a, String b) =>
      Row(spacing: 10, children: [field(a), field(b)]);
  Widget controls() => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    spacing: 12,
    children: [
      Row(
        children: [
          Text('球头铣刀', style: label(size: 14, bold: true)),
          const Spacer(),
          if (balls.isNotEmpty)
            PopupMenuButton<Json>(
              tooltip: '选择现有球刀',
              enabled: !waiting,
              onSelected: tool,
              itemBuilder: (_) => [
                for (final t in balls)
                  PopupMenuItem(
                    value: t,
                    child: Text(
                      'T${t['id']}　Ø${dimensionText(t['diameter'])}　伸出 ${dimensionText(t['length'])} mm',
                    ),
                  ),
              ],
              child: Text('从刀库选取 ▾', style: label(color: accent)),
            )
          else
            Text('自动分配刀号', style: label(color: muted)),
        ],
      ),
      pair('diameter', 'flute'),
      pair('length', 'holder'),
      Text('切削参数', style: label(size: 14, bold: true)),
      pair('step', 'depth'),
      pair('feed', 'rpm'),
      Text('分度姿态', style: label(size: 14, bold: true)),
      pair('angle', 'c'),
      if (canRefine)
        SwitchListTile(
          value: multi,
          contentPadding: EdgeInsets.zero,
          dense: true,
          title: Text('多方向自动补切', style: label(size: 14, bold: true)),
          onChanged: waiting
              ? null
              : (value) => setState(() {
                  multi = value;
                  plan = null;
                  error = null;
                }),
        ),
      if (multi)
        Text(
          '从所选姿态和正交方向试切，最多六组。摆角为零时也会尝试 25°。每组须在两档网格上都有效，最后复核侧向、局部缺料和负载。',
          style: label(color: aqua).copyWith(height: 1.5),
        ),
      if (canRefine)
        SwitchListTile(
          contentPadding: EdgeInsets.zero,
          dense: true,
          value: guided,
          title: Text('随形变角精修', style: label(size: 14, bold: true)),
          onChanged: waiting
              ? null
              : (v) => setState(() {
                  guided = v;
                  plan = null;
                  error = null;
                }),
        ),
      if (guided) ...[
        pair('lead', 'lean'),
        pair('max_tilt', 'scallop'),
        Text(
          '根据球刀包络法向调整姿态。按平面理论残高限制行距，曲面需复核。受阻时退回分度刀路，自动执行双网格预演。',
          style: label(color: aqua).copyWith(height: 1.45),
        ),
      ],
      if (canRefine && !multi && !guided)
        CheckboxListTile(
          title: Text('同时校验加密网格', style: label(size: 13)),
          contentPadding: EdgeInsets.zero,
          controlAffinity: ListTileControlAffinity.leading,
          dense: true,
          value: refine,
          onChanged: waiting
              ? null
              : (value) => setState(() {
                  refine = value!;
                  plan = null;
                  error = null;
                }),
        ),
      Text(
        'A 轴可在 ±35° 内分度，C 轴控制方向。进退刀沿主轴，行距和分层上限均为刀具半径。',
        style: label(color: muted).copyWith(height: 1.55),
      ),
    ],
  );
  Widget area(Json item, String title) => Expanded(
    child: Container(
      padding: const EdgeInsets.all(10),
      color: ground,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Text(title, style: label(color: muted)),
          const SizedBox(height: 8),
          if (item['map'] != null)
            SizedBox(
              height: 126,
              child: RepaintBoundary(
                child: CustomPaint(painter: SolidMap(item['map'])),
              ),
            ),
          const SizedBox(height: 6),
          Text(
            '${numText(item['residual_mm3'], 3)} mm³',
            style: label(number: true, size: 16, bold: true),
          ),
          const SizedBox(height: 4),
          Text(
            "${item['high']} 列余量超差",
            style: label(color: item['high'] == 0 ? aqua : amber),
          ),
        ],
      ),
    ),
  );
  Widget result() {
    final p = plan;
    final fine = p?['fine'] as Json?;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: 12,
      children: [
        Text('全深度余料对照', style: label(size: 14, bold: true)),
        Row(
          spacing: 10,
          children: [
            area(widget.solid, '当前程序'),
            if (p != null) area(p['after'], '补切预演'),
          ],
        ),
        Wrap(
          spacing: 12,
          runSpacing: 5,
          children: [
            for (final (name, color) in [
              ('目标内', aqua),
              ('余量超差', amber),
              ('缺料超差', danger),
            ])
              Row(
                mainAxisSize: MainAxisSize.min,
                spacing: 6,
                children: [
                  dot(color),
                  Text(name, style: label(color: muted, size: 11)),
                ],
              ),
          ],
        ),
        if (waiting) ...[
          const LinearProgressIndicator(minHeight: 2),
          Text(
            multi
                ? '正在逐方向重放刀路并复查余料。复杂零件可能需要几分钟。'
                : refine
                ? '正在两档网格上重放原程序和补切刀路。大型零件可能需要几分钟。'
                : '正在计算刀具可达区并重放进退刀、切削和换刀…',
            style: label(color: muted),
          ),
        ] else if (error != null)
          Text(error!, style: label(color: danger, size: 14))
        else if (p == null) ...[
          Text(
            '刀路从程序终态开始。球刀沿当前分度方向接近余料，经过 CAD 曲面、刀杆、刀柄、夹具和支撑检查后才能追加。',
            style: label(size: 13).copyWith(height: 1.6),
          ),
          Text(
            '适用于局部余量。遮挡、刀具伸出和程序容量可能限制可加工区域。预演不会覆盖原程序。',
            style: label(color: muted).copyWith(height: 1.55),
          ),
        ] else ...[
          Text(
            '可再去除  ${numText(p['gain'], 3)} mm³',
            style: label(size: 18, bold: true, color: aqua),
          ),
          if (p['flow'] != null)
            Text(
              "实际行距上限 ${numText(p['flow']['step'], 4)} mm　·　五轴联动 ${p['flow']['joint']} 段　·　单转轴 ${p['flow']['single']} 段",
              style: label(color: aqua),
            ),
          if (p['stages'] != null) ...[
            Text(
              "采用 ${p['stages'].length} / ${p['trials'].length} 个方向",
              style: label(bold: true, color: aqua),
            ),
            for (final stage in p['stages'])
              Text(
                "A ${dimensionText(stage['a'])}°   C ${dimensionText(stage['c'])}°     −${numText(stage['gain'], 3)} mm³",
                style: label(number: true),
              ),
            for (final attempt in p['trials'])
              if (attempt['reason'] != null)
                Text(
                  "A ${dimensionText(attempt['a'])}°   C ${dimensionText(attempt['c'])}°   ${attempt['reason']}",
                  style: label(color: muted),
                ),
          ],
          if (fine != null)
            Text(
              '加密网格 ${dimensionText(fine['pitch'])} mm　·　余料 ${numText(fine['before']['residual_mm3'], 3)} → ${numText(fine['after']['residual_mm3'], 3)} mm³　·　${fine['after']['high']} 列余量超差',
              style: label(
                color: fine['after']['high'] == 0 ? aqua : amber,
              ).copyWith(height: 1.5),
            ),
          Text(
            'T${p['tool']} 球刀　·　${p['cycles']} 次换刀　·　增加 ${numText(p['seconds'] / 60, 2)} 分钟',
            style: label(size: 13),
          ),
          Text(
            "${p['strokes']} 组进退刀　·　${p['segments']} 段运动　·　缺料 ${numText(p['after']['missing_mm3'], 4)} mm³",
            style: label(),
          ),
          Text(
            "伸出 / 刀径 ${numText(double.parse(fields['length']!.text) / double.parse(fields['diameter']!.text), 2)}　·　综合验收提供静挠度估算，未计振动。",
            style: label(color: amber),
          ),
          if ((p['blocked'] ?? 0) > 0)
            Text(
              "跳过 ${p['blocked']} 组受阻路径，首个原因是${p['reason']}。",
              style: label(color: amber),
            ),
          if ((p['omitted'] ?? 0) > 0)
            Text("程序容量有限，另有 ${p['omitted']} 组未纳入。", style: label(color: amber)),
          if ((p['light'] ?? 0) > 0)
            Text(
              "已排除 ${p['light']} 组去料不足 0.003 mm³ 的路径。",
              style: label(color: muted),
            ),
          if (p['checks'] != null)
            Text(
              "X / Y 向余量超差 ${p['checks']['lateral']['x']['high']} / ${p['checks']['lateral']['y']['high']} 列。局部加密余量超差 ${p['checks']['adaptive']['high']} 列。追加后请做综合验收。",
              style: label(color: amber).copyWith(height: 1.5),
            )
          else
            Text(
              fine == null
                  ? '仅检查了当前网格。追加后请复核加密网格、侧向偏差及负载。'
                  : '两档网格均未检测到新增缺料。追加后请复核侧向偏差及负载。',
              style: label(color: muted).copyWith(height: 1.5),
            ),
        ],
      ],
    );
  }

  @override
  Widget build(BuildContext context) => PopScope(
    canPop: !waiting,
    child: Dialog(
      insetPadding: const EdgeInsets.all(14),
      backgroundColor: panel,
      shape: const RoundedRectangleBorder(),
      child: SizedBox(
        width: 840,
        height: 650,
        child: Padding(
          padding: const EdgeInsets.all(18),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                '余料补切   /   ${widget.job.name}',
                style: label(size: 17, bold: true),
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
              ),
              const SizedBox(height: 16),
              Expanded(
                child: SingleChildScrollView(
                  child: LayoutBuilder(
                    builder: (_, box) {
                      final form = Material(
                        color: wash,
                        child: Padding(
                          padding: const EdgeInsets.all(14),
                          child: controls(),
                        ),
                      );
                      final review = Container(
                        color: wash,
                        padding: const EdgeInsets.all(14),
                        child: result(),
                      );
                      if (box.maxWidth < 680) {
                        return Column(
                          spacing: 12,
                          crossAxisAlignment: CrossAxisAlignment.stretch,
                          children: [form, review],
                        );
                      }
                      return Row(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 14,
                        children: [
                          Expanded(flex: 9, child: form),
                          Expanded(flex: 11, child: review),
                        ],
                      );
                    },
                  ),
                ),
              ),
              const SizedBox(height: 12),
              Align(
                alignment: Alignment.centerRight,
                child: Wrap(
                  runSpacing: 6,
                  spacing: 8,
                  alignment: WrapAlignment.end,
                  children: [
                    TextButton(
                      onPressed: waiting ? null : () => Navigator.pop(context),
                      child: const Text('取消'),
                    ),
                    if (plan == null)
                      FilledButton(
                        onPressed: waiting ? null : preview,
                        child: Text(waiting ? '正在预演…' : '预演补切'),
                      )
                    else
                      FilledButton(
                        onPressed: () => Navigator.pop(context, plan),
                        child: const Text('追加到程序'),
                      ),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    ),
  );
}
