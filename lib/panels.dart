import 'dart:math' as math;
import 'diagnostics.dart';
import 'engine.dart';
import 'package:material_ui/material_ui.dart';

const accent = Color(0xffff6945),
    blue = accent,
    panel = Color(0xff171b21),
    ink = Color(0xfff1f4f7),
    muted = Color(0xffa2adbc),
    line = Color(0xff323943),
    wash = Color(0xff20262e),
    ground = Color(0xff0d1014),
    aqua = Color(0xff53d9ab),
    soft = Color(0xff3d2927),
    amber = Color(0xffffb450);
const mono = 'Consolas';
const danger = Color(0xffff635e);

// A separate container keeps each tooltip's OverlayPortal linked to its
// own control when the Windows accessibility tree is rebuilt.
Widget controlTooltip({required String message, required Widget child}) =>
    Semantics(
      container: true,
      child: Tooltip(message: message, child: child),
    );

String numText(num v, [int digits = 0]) => v.toStringAsFixed(digits);
String dimensionText(num v) =>
    numText(v, 4).replaceFirst(RegExp(r'\.?0+$'), '');
String clockText(double t) {
  final ticks = (t * 100).round();
  String pad(int v) => v.toString().padLeft(2, '0');
  return '${pad(ticks ~/ 6000)}:${pad((ticks ~/ 100) % 60)}.${pad(ticks % 100)}';
}

String motion(double k) => switch (k.toInt()) {
  0 => '快速定位',
  1 => '直线进给',
  2 => '顺时针圆弧',
  3 => '逆时针圆弧',
  4 => '停留',
  6 => '换刀',
  7 => '主轴调速',
  8 => '停机翻面装夹',
  _ => '待机',
};
TextStyle label({
  double size = 12,
  Color color = ink,
  bool bold = false,
  bool number = false,
}) => TextStyle(
  fontSize: size,
  color: color,
  fontWeight: bold ? FontWeight.w600 : FontWeight.w400,
  fontFamily: number ? mono : null,
  height: 1.24,
);
Widget dot(Color color) => Container(
  width: 6,
  height: 6,
  decoration: BoxDecoration(color: color, shape: BoxShape.circle),
);
Widget title(IconData icon, String text, {String? tag}) => Container(
  height: 32,
  padding: const EdgeInsets.symmetric(horizontal: 16),
  decoration: const BoxDecoration(
    color: wash,
    border: Border.symmetric(horizontal: BorderSide(color: line)),
  ),
  child: Row(
    children: [
      Icon(icon, color: accent, size: 16),
      const SizedBox(width: 9),
      Text(text, style: label(bold: true)),
      const Spacer(),
      if (tag != null)
        Text(tag, style: label(color: muted, size: 11, number: true)),
    ],
  ),
);

const axisColors = [
  Color(0xffe15559),
  aqua,
  Color(0xff68acff),
  Color(0xffc4a2ff),
  Color(0xff6ad4e9),
];

class AxisBar extends CustomPainter {
  final double value;
  final Color color;
  AxisBar(this.value, this.color);
  @override
  void paint(Canvas c, Size s) {
    final p = Paint()
      ..strokeWidth = 3
      ..strokeCap = StrokeCap.round;
    c.drawLine(Offset(0, 5), Offset(s.width, 5), p..color = line);
    c.drawLine(
      Offset(s.width / 2, 5),
      Offset(s.width * (.5 + .49 * value.clamp(-1, 1)), 5),
      p..color = color,
    );
    c.drawLine(
      Offset(s.width / 2, 0),
      Offset(s.width / 2, 10),
      p
        ..color = muted
        ..strokeWidth = 1,
    );
  }

  @override
  bool shouldRepaint(AxisBar old) => old.value != value;
}

const cutterTypes = {
  'standard': '平底立铣刀',
  'ball': '球头铣刀',
  'drill': '麻花钻',
  'v': 'V 形刀',
  'bull': '圆鼻铣刀',
};
String cutterType(Json tool) =>
    tool['ball'] == true ? 'ball' : tool['profile'] ?? 'standard';
String cutterLabel(Json tool) {
  final type = cutterType(tool);
  final detail = switch (type) {
    'v' || 'drill' => '  ${tool["angle"]}°',
    'bull' => '  R${tool["corner"]}',
    _ => '',
  };
  return '${cutterTypes[type]}$detail';
}

class CutterIcon extends CustomPainter {
  final String type;
  final double angle, flat, corner;
  CutterIcon(Json t)
    : type = cutterType(t),
      angle = (t['angle'] ?? 0).toDouble(),
      flat = (t['tip'] ?? 0) / math.max(t['diameter'] ?? 0, 0.1),
      corner = (t['corner'] ?? 0) * 2 / math.max(t['diameter'] ?? 0, 0.1);
  @override
  void paint(Canvas c, Size s) {
    final p = Paint();
    for (final (y, w, h) in [
      (0.0, 22.0, 8.0),
      (8.0, 30.0, 5.0),
      (13.0, 18.0, 8.0),
      (21.0, 13.0, 10.0),
    ]) {
      final r = Rect.fromLTWH(18 - w / 2, y, w, h);
      p.shader = const LinearGradient(
        colors: [ground, muted, Colors.white, muted, ground],
      ).createShader(r);
      c.drawRect(r, p);
    }
    final end = Path()
      ..moveTo(12, 31)
      ..lineTo(24, 31);
    if (type == 'v' || type == 'drill') {
      final d = 6 * flat.clamp(0.0, 1.0);
      final h = ((6 - d) / math.tan(angle.clamp(20, 175) * math.pi / 360))
          .clamp(1.0, 18.0);
      end
        ..lineTo(24, 55 - h)
        ..lineTo(18 + d, 55)
        ..lineTo(18 - d, 55)
        ..lineTo(12, 55 - h);
    } else {
      final r = type == 'ball' ? 6.0 : 6 * corner.clamp(0.0, 1.0);
      end
        ..lineTo(24, 55 - r)
        ..quadraticBezierTo(24, 55, 24 - r, 55)
        ..lineTo(12 + r, 55)
        ..quadraticBezierTo(12, 55, 12, 55 - r);
    }
    end.close();
    final gold = type == 'v' || type == 'standard';
    p.shader = LinearGradient(
      colors: gold
          ? [const Color(0xff915d1d), const Color(0xffffe7a5), amber]
          : [muted, ink, muted],
    ).createShader(const Rect.fromLTWH(12, 31, 12, 24));
    c.drawPath(end, p);
    c.save();
    c.clipPath(end);
    p.shader = null;
    for (var y = 41.0; y < 65.0; y += 5.5) {
      c.drawLine(
        Offset(11, y),
        Offset(25, y - (type == 'v' ? 2 : 7)),
        p
          ..color = ground.withValues(alpha: 0.58)
          ..strokeWidth = 2.5,
      );
    }
    c.restore();
  }

  @override
  bool shouldRepaint(CutterIcon old) =>
      old.type != type ||
      old.angle != angle ||
      old.flat != flat ||
      old.corner != corner;
}

Widget metric(String name, String value, {Color color = ink}) => Padding(
  padding: const EdgeInsets.symmetric(horizontal: 15, vertical: 2.5),
  child: Row(
    children: [
      Text(name, style: label(color: muted)),
      const SizedBox(width: 6),
      Expanded(
        child: Align(
          alignment: Alignment.centerRight,
          child: FittedBox(
            fit: BoxFit.scaleDown,
            child: Text(
              value,
              style: label(bold: true, color: color, number: true, size: 13),
            ),
          ),
        ),
      ),
    ],
  ),
);

final _lineNumMuted = label(size: 11, color: muted, number: true);
final _lineNumBlue = label(size: 11, color: blue, number: true);
final _lineNumDanger = label(size: 11, color: danger, number: true);
final _codeInk = label(number: true, size: 12, color: ink);
final _codeComment = label(number: true, size: 12, color: aqua);
final _codeBlueBold = label(number: true, size: 12, bold: true, color: blue);
final _codeDangerBold = label(number: true, size: 12, bold: true, color: danger);
final _activeBlueBg = blue.withValues(alpha: .10);
final _activeDangerBg = danger.withValues(alpha: .10);

class ProgramPanel extends StatefulWidget {
  final Job job;
  final List<double> d;
  final ValueChanged<double> seek;
  final VoidCallback edit;
  const ProgramPanel(this.job, this.d, this.seek, this.edit, {super.key});
  @override
  State<ProgramPanel> createState() => _ProgramPanelState();
}

class _ProgramPanelState extends State<ProgramPanel> {
  final controller = ScrollController();
  bool follow = true;
  @override
  void dispose() {
    controller.dispose();
    super.dispose();
  }

  void locate() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || !controller.hasClients || !follow) return;
      final p = controller.position;
      final target = ((widget.d[11] - 1) * 25 - p.viewportDimension * .38)
          .clamp(0.0, p.maxScrollExtent);
      if ((p.pixels - target).abs() > 1) controller.jumpTo(target);
    });
  }

  @override
  void initState() {
    super.initState();
    locate();
  }

  @override
  void didUpdateWidget(ProgramPanel old) {
    super.didUpdateWidget(old);
    if (old.job != widget.job) follow = true;
    if (old.d[11] != widget.d[11] || old.job != widget.job) locate();
  }

  @override
  Widget build(BuildContext context) {
    final job = widget.job,
        s = job.setup,
        d = widget.d,
        t = d[12] < 0 ? null : job.tool(d[12].toInt());
    String mm(String k) => dimensionText(s[k]);
    final stock = s['round'] == true
        ? 'Ø${mm('width')} × ${mm('height')}'
        : '${mm('width')} × ${mm('depth')} × ${mm('height')}';
    final tight = MediaQuery.sizeOf(context).height < 695;
    return ColoredBox(
      color: panel,
      child: Column(
        children: [
          title(Icons.view_in_ar_outlined, '加工任务', tag: 'G54'),
          Padding(
            padding: const EdgeInsets.fromLTRB(15, 12, 10, 5),
            child: Row(
              children: [
                const Icon(Icons.description_outlined, size: 16, color: blue),
                const SizedBox(width: 8),
                Expanded(
                  child: Text(
                    job.name,
                    style: label(bold: true, size: 13),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                  ),
                ),
              ],
            ),
          ),
          metric(job.info['custom'] == true ? 'STL 毛坯' : '毛坯', stock),
          if (!tight) ...[
            metric('采样间距', '${numText(s['pitch'], 4)} mm'),
            metric('刀路长度', '${numText(job.info['length'], 1)} mm'),
            metric('运动段', '${job.info['segments']}'),
          ],
          const SizedBox(height: 6),
          title(
            Icons.code,
            '数控程序',
            tag: 'L${d[11].toInt()} / ${job.source.length}',
          ),
          Expanded(
            child: NotificationListener<ScrollNotification>(
              onNotification: (n) {
                if (n is UserScrollNotification && follow) {
                  setState(() => follow = false);
                }
                return false;
              },
              child: Material(
                color: panel,
                child: ListView.builder(
                  controller: controller,
                  itemExtent: 25,
                  itemCount: job.source.length,
                  padding: EdgeInsets.zero,
                  addAutomaticKeepAlives: false,
                  addRepaintBoundaries: false,
                  itemBuilder: (context, index) {
                    final line = index + 1;
                    final active = d[11] == line;
                    final alarm = d[22] > 0;
                    final color = alarm ? danger : blue;
                    final source = job.source[index];
                    return Tooltip(
                      message: source,
                      waitDuration: const Duration(milliseconds: 650),
                      child: Ink(
                        color: active
                            ? (alarm ? _activeDangerBg : _activeBlueBg)
                            : panel,
                        child: InkWell(
                          onTap: () => widget.seek(job.lineTime(line, 0)),
                          child: Row(
                            children: [
                              Container(
                                width: 3,
                                color: active ? color : Colors.transparent,
                              ),
                              const SizedBox(width: 5),
                              SizedBox(
                                width: job.source.length > 9999 ? 43 : 34,
                                child: Text(
                                  '$line',
                                  textAlign: TextAlign.end,
                                  style: active
                                      ? (alarm ? _lineNumDanger : _lineNumBlue)
                                      : _lineNumMuted,
                                ),
                              ),
                              const SizedBox(width: 9),
                              Expanded(
                                child: Text(
                                  source,
                                  maxLines: 1,
                                  softWrap: false,
                                  overflow: TextOverflow.ellipsis,
                                  style: active
                                      ? (alarm
                                            ? _codeDangerBold
                                            : _codeBlueBold)
                                      : source.startsWith('(')
                                      ? _codeComment
                                      : _codeInk,
                                ),
                              ),
                              const SizedBox(width: 5),
                            ],
                          ),
                        ),
                      ),
                    );
                  },
                ),
              ),
            ),
          ),
          Row(
            mainAxisAlignment: MainAxisAlignment.spaceAround,
            children: [
              TextButton.icon(
                onPressed: () {
                  setState(() => follow = !follow);
                  locate();
                },
                icon: Icon(
                  follow ? Icons.my_location : Icons.location_searching,
                  size: 16,
                  color: follow ? blue : muted,
                ),
                label: Text(
                  follow ? '跟随当前行' : '定位当前行',
                  style: label(color: follow ? blue : muted),
                ),
              ),
              TextButton.icon(
                onPressed: widget.edit,
                icon: const Icon(Icons.edit_outlined, size: 15),
                label: Text('编辑', style: label()),
              ),
            ],
          ),
          if (!tight && t == null)
            title(Icons.build_outlined, '空主轴', tag: '刀叉持刀'),
          if (!tight && t != null) ...[
            title(Icons.build_outlined, '当前刀具', tag: 'T${t['id']}'),
            Padding(
              padding: const EdgeInsets.fromLTRB(14, 10, 10, 11),
              child: Row(
                children: [
                  RepaintBoundary(
                    child: CustomPaint(
                      size: const Size(36, 56),
                      painter: CutterIcon(t),
                    ),
                  ),
                  const SizedBox(width: 12),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      spacing: 4,
                      children: [
                        Text(
                          cutterLabel(t),
                          style: label(bold: true, size: 13),
                        ),
                        Text(
                          'Ø${dimensionText(t['diameter'])} mm  ·  ${t['teeth']} 刃${t['profile'] == 'v' ? '  平尖 ${dimensionText(t['tip'])}' : ''}',
                          style: label(color: muted),
                        ),
                        Text(
                          '刃长 ${dimensionText(t['flute'])}   伸出 ${dimensionText(t['length'])}'
                          '${((t['shank'] as num? ?? 0) > (t['diameter'] as num? ?? 0)) ? '   柄径 ${dimensionText(t['shank'])}' : ''}'
                          '${((t['taper'] as num? ?? 0) > 0) ? '   锥度 ${dimensionText(t['taper'])}°' : ''}',
                          style: label(size: 11, color: muted),
                        ),
                      ],
                    ),
                  ),
                ],
              ),
            ),
          ],
        ],
      ),
    );
  }
}

class Readout extends StatelessWidget {
  final List<double> d;
  final Job job;
  final Json? report;
  final bool machineCoords;
  final VoidCallback toggle, inspectReport;
  const Readout(
    this.job,
    this.d,
    this.report, {
    super.key,
    required this.machineCoords,
    required this.toggle,
    required this.inspectReport,
  });
  @override
  Widget build(BuildContext context) {
    final t = d[12] < 0 ? null : job.tool(d[12].toInt());
    final load = d[17] > 0 ? d[16] / d[17] : 0.0;
    final chip = t != null && d[13] > 0 && d[15] != 0
        ? d[14] / d[13] / (t['teeth'] as num)
        : 0.0;
    final compare = report?['deviation'];
    final torque = d[13].abs() > 0.001
        ? d[24] * 60000 / (2 * math.pi * d[13].abs())
        : 0.0;
    final drive = job.setup['drive'];
    final ratio = math.max(
      torque / drive['torque_nm'],
      d[24] / drive['power_kw'],
    );
    double coord(int i) => machineCoords && i < 3 ? d[27 + i] : d[i];
    return ListView(
      padding: EdgeInsets.zero,
      children: [
        InkWell(
          onTap: toggle,
          child: title(
            Icons.swap_horiz,
            t == null
                ? '主轴安装面坐标'
                : machineCoords
                ? '机床刀尖坐标'
                : '工件坐标',
            tag: machineCoords ? 'MCS   ↔' : 'G54   ↔',
          ),
        ),
        const SizedBox(height: 8),
        for (int i = 0; i < 5; i++)
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 3),
            child: Row(
              children: [
                Text(
                  'XYZAC'[i],
                  style: label(
                    number: true,
                    color: axisColors[i],
                    bold: true,
                    size: 13,
                  ),
                ),
                const SizedBox(width: 15),
                Expanded(
                  child: CustomPaint(
                    size: const Size(100, 10),
                    painter: AxisBar(
                      i == 4
                          ? d[i].remainder(360) / 360
                          : coord(i) / [134, 145, 225, 40][i],
                      axisColors[i],
                    ),
                  ),
                ),
                SizedBox(
                  width: 103,
                  child: Text(
                    numText(coord(i), 3),
                    textAlign: TextAlign.end,
                    style: label(number: true, size: 16, bold: true),
                  ),
                ),
              ],
            ),
          ),
        const SizedBox(height: 4),
        if (d.length >= 58) ...[
          title(Icons.timeline, '机床轴动态', tag: 'TCP'),
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 6),
            child: Column(
              children: [
                for (int i = -1; i < 5; i++)
                  Row(
                    children: [
                      SizedBox(
                        width: 23,
                        child: Text(
                          i < 0 ? '轴' : 'XYZAC'[i],
                          style: label(color: i < 0 ? muted : axisColors[i]),
                        ),
                      ),
                      for (int k = 0; k < 2; k++)
                        Expanded(
                          child: Text(
                            i < 0
                                ? ['速度', '加速度'][k]
                                : '${numText(d[48 + k * 5 + i], 2)} ${i < 3 ? 'mm' : '°'}/s${k == 1 ? '²' : ''}',
                            textAlign: TextAlign.end,
                            style: label(
                              number: i >= 0,
                              color: i < 0 ? muted : ink,
                              size: 11,
                            ),
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                          ),
                        ),
                    ],
                  ),
              ],
            ),
          ),
        ],
        title(Icons.speed, '切削参数', tag: t == null ? '空主轴' : 'T${t['id']}'),
        const SizedBox(height: 5),
        metric('主轴转速', '${numText(d[13])} r/min'),
        metric('实际进给', '${numText(d[14])} mm/min', color: blue),
        metric('切削线速度', '${numText(d[25], 1)} m/min'),
        metric('每齿进给', '${numText(chip, 3)} mm'),
        metric('冷却指令', d[19] == 1 ? '开启' : '关闭'),
        const SizedBox(height: 4),
        title(
          Icons.layers_outlined,
          '毛坯去除率',
          tag: '${numText(load * 100, 2)}%',
        ),
        Padding(
          padding: const EdgeInsets.fromLTRB(15, 12, 15, 8),
          child: LinearProgressIndicator(
            minHeight: 4,
            value: load.clamp(0, 1),
            color: aqua,
            backgroundColor: line,
          ),
        ),
        metric('工件材质', job.materialName),
        metric(
          '固定方式',
          job.fixtureName,
          color: job.holding == Holding.loose ? amber : ink,
        ),
        metric('已去除', '${numText(d[16] / 1000, 3)} cm³'),
        metric(
          '剩余质量',
          '${numText((d[17] - d[16]) * job.setup['density'] / 1000, 2)} g',
        ),
        metric('去除率', '${numText(d[18], 2)} cm³/min'),
        const SizedBox(height: 4),
        title(
          Icons.electric_bolt_outlined,
          '主轴负载估算',
          tag: '${numText(ratio * 100, 1)} %',
        ),
        const SizedBox(height: 5),
        Padding(
          padding: const EdgeInsets.fromLTRB(15, 6, 15, 9),
          child: LinearProgressIndicator(
            minHeight: 4,
            value: ratio.clamp(0.0, 1.0).toDouble(),
            backgroundColor: line,
            color: ratio > 1 ? danger : accent,
          ),
        ),
        metric('估计扭矩', '${numText(torque, 3)} N·m'),
        metric('切削功率', '${numText(d[24], 3)} kW'),
        metric('等效切向力', '${numText(d[26], 1)} N'),
        const SizedBox(height: 4),
        InkWell(
          onTap: inspectReport,
          child: title(Icons.analytics_outlined, '校验报告', tag: '详情  ↗'),
        ),
        Padding(
          padding: const EdgeInsets.fromLTRB(15, 9, 15, 7),
          child: Row(
            children: [
              dot(report == null ? muted : verdictColor(report!)),
              const SizedBox(width: 7),
              Expanded(
                child: Text(
                  report == null ? '待校验' : verdict(report!),
                  style: label(
                    bold: true,
                    color: report == null ? muted : verdictColor(report!),
                  ),
                ),
              ),
              if (report != null)
                Text(
                  '${numText(report!['ms'])} ms',
                  style: label(number: true, color: muted, size: 11),
                ),
            ],
          ),
        ),
        if (report != null) ...[
          if (report!['solid']?['available'] == true) ...[
            metric(
              '目标去料覆盖率',
              '${numText(report!['solid']['coverage_pct'], 3)} %',
            ),
            metric(
              '三维余量',
              '${numText(report!['solid']['residual_mm3'], 2)} mm³',
              color: report!['solid']['high'] > 0 ? amber : aqua,
            ),
            metric(
              '三维缺料',
              '${numText(report!['solid']['missing_mm3'], 3)} mm³',
              color: report!['solid']['deep'] > 0 ? danger : aqua,
            ),
          ],
          metric('负载峰值', '${numText(report!['process']['ratio'] * 100, 1)} %'),
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 15, vertical: 8),
            child: SizedBox(
              height: 36,
              child: RepaintBoundary(
                child: CustomPaint(
                  painter: LoadPlot(
                    report!['process']['curve'],
                    d[10] / job.duration,
                  ),
                ),
              ),
            ),
          ),
        ],
        if (compare != null) ...[
          metric('最大欠切', '${numText(compare[1], 3)} mm'),
          metric('最大过切', '${numText((compare[0] as num).abs(), 3)} mm'),
          metric('上表面多余体积', '${numText(compare[2], 2)} mm³'),
          for (final (field, caption) in [
            ('left_at', '最大欠切点'),
            ('over_at', '最大过切点'),
          ])
            if (report?[field] != null)
              metric(
                caption,
                'X ${numText(report![field][0], 3)}  Y ${numText(report![field][1], 3)}',
              ),
        ],
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 15, vertical: 6),
          child: Text(
            '仅检查建模范围内的干涉。仿真结果不能作为实机放行依据。',
            style: label(size: 11, color: muted).copyWith(height: 1.55),
          ),
        ),
      ],
    );
  }
}
