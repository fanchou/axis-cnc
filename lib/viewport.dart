import 'dart:math' as math;
import 'dart:ui' as ui;
import 'package:material_ui/material_ui.dart';
import 'engine.dart';
import 'panels.dart';

Widget surfaceView(
  Frame frame,
  bool detail, {
  int? mainTextureId,
  int? detailTextureId,
}) {
  final img = frame.image;
  if (img != null) {
    return RepaintBoundary(child: CustomPaint(painter: Camera(img, detail)));
  }
  final id = detail ? detailTextureId : mainTextureId;
  if (id != null && id >= 0) {
    return RepaintBoundary(
      child: Texture(textureId: id, filterQuality: FilterQuality.low),
    );
  }
  return const ColoredBox(color: ground);
}

class FixtureView extends StatelessWidget {
  const FixtureView({
    super.key,
    required this.seating,
    required this.contacts,
    required this.job,
    required this.frame,
    required this.error,
    this.mainTextureId,
    this.showSurface = true,
  });
  final Job job;
  final Json? seating;
  final bool contacts;
  final Frame? frame;
  final String? error;
  final int? mainTextureId;
  final bool showSurface;

  @override
  Widget build(BuildContext context) {
    if (error != null) return Center(child: SelectableText(error!));
    if (frame == null) return const Center(child: CircularProgressIndicator());
    final a = seating;
    final loose = (a?['loose'] ?? 0) > 0;
    return LayoutBuilder(
      builder: (_, box) => Stack(
        fit: StackFit.expand,
        children: [
          if (showSurface) surfaceView(frame!, false, mainTextureId: mainTextureId),
          Positioned(
            left: 18,
            top: 15,
            right: 18,
            child: Row(
              children: [
                const Icon(
                  Icons.settings_input_component,
                  size: 17,
                  color: accent,
                ),
                const SizedBox(width: 9),
                Text(job.fixtureName, style: label(size: 16, bold: true)),
                const SizedBox(width: 12),
                Expanded(
                  child: Text(
                    '工件与刀具已隐藏   /   A0  C0',
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: label(color: muted),
                  ),
                ),
              ],
            ),
          ),
          if (box.maxHeight > 220)
            Positioned(
              left: 14,
              bottom: 12,
              right: 14,
              child: Container(
                color: ground.withValues(alpha: .89),
                padding: const EdgeInsets.symmetric(
                  vertical: 9,
                  horizontal: 12,
                ),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    if (a != null && a['seated_mm2'] != null) ...[
                      Wrap(
                        spacing: 14,
                        runSpacing: 5,
                        children: [
                          Text(
                            '${contacts ? '绿色斜纹  ·  ' : ''}底面接触  ${numText(a['seated_mm2'], 2)} mm²',
                            style: label(
                              size: 13,
                              bold: true,
                              color: contacts ? aqua : ink,
                            ),
                          ),
                          if (job.holding.hasJaws)
                            Text(
                              "接触夹爪  ${a['jaw_contacts']} / ${a['jaws']}",
                              style: label(size: 13),
                            ),
                          if (loose)
                            Text(
                              "装夹待复核  ${a['loose']} 件",
                              style: label(color: amber, size: 13),
                            ),
                        ],
                      ),
                      const SizedBox(height: 5),
                    ],
                    Text(
                      contacts
                          ? '按当前余料网格标示支撑面的几何接触，未计算压强、夹紧力或胶层强度。'
                          : job.fixtureDescription,
                      style: label(
                        size: 13,
                        color: job.holding == Holding.loose ? amber : muted,
                      ).copyWith(height: 1.55),
                    ),
                  ],
                ),
              ),
            ),
        ],
      ),
    );
  }
}

/// In design mode the renderer shows the full, unprojected reference mesh.
class DesignView extends StatelessWidget {
  const DesignView({
    super.key,
    required this.job,
    required this.frame,
    required this.error,
    this.mainTextureId,
    this.showSurface = true,
  });
  final Job job;
  final Frame? frame;
  final String? error;
  final int? mainTextureId;
  final bool showSurface;

  @override
  Widget build(BuildContext context) {
    if (error != null) return Center(child: SelectableText(error!));
    if (frame == null) return const Center(child: CircularProgressIndicator());
    final part = job.info['part'];
    final dims =
        part?['dimensions'] ??
        (job.info['model'] as List).map((n) => numText(n, 2)).join(' × ');
    final String? pass = job.info['workpiecePass'];
    return LayoutBuilder(
      builder: (_, box) => Stack(
        fit: StackFit.expand,
        children: [
          if (showSurface) surfaceView(frame!, false, mainTextureId: mainTextureId),
          Positioned(
            left: 18,
            top: 16,
            right: 18,
            child: Row(
              children: [
                const Icon(Icons.view_in_ar, color: accent, size: 18),
                const SizedBox(width: 8),
                Flexible(
                  child: Text(
                    'CAD 目标   /   ${job.name}',
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: label(size: 16, bold: true),
                  ),
                ),
                const SizedBox(width: 14),
                if (box.maxWidth > 375)
                  Text(
                    '$dims mm',
                    style: label(color: muted, number: true, size: 14),
                  ),
              ],
            ),
          ),
          if (box.maxHeight > 210)
            Positioned(
              left: 18,
              bottom: 15,
              right: 18,
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                mainAxisSize: MainAxisSize.min,
                children: [
                  if (pass != null) ...[
                    Text(
                      pass,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: label(
                        size: 13,
                        color: part?['complete'] == true ? aqua : amber,
                        bold: true,
                      ),
                    ),
                    const SizedBox(height: 5),
                  ],
                  Text(
                    '拖动旋转    滚轮缩放    双击复位',
                    style: label(size: 12, color: muted),
                  ),
                ],
              ),
            ),
        ],
      ),
    );
  }
}

class MachiningView extends StatelessWidget {
  final ValueChanged<double>? onChangeTime;
  final bool liveExchange;
  final Frame? frame;
  final bool detail;
  final bool wide;
  final bool inspecting;
  final Job job;
  final bool showTool;
  final String? error;
  final int? mainTextureId, detailTextureId;
  final bool showSurface;
  final VoidCallback onTop, onDetail;
  const MachiningView({
    super.key,
    this.onChangeTime,
    this.liveExchange = false,
    required this.frame,
    required this.job,
    required this.showTool,
    required this.detail,
    this.wide = false,
    this.inspecting = false,
    required this.error,
    this.mainTextureId,
    this.detailTextureId,
    this.showSurface = true,
    required this.onTop,
    required this.onDetail,
  });

  @override
  Widget build(BuildContext context) {
    final f = frame;
    if (error != null) return Center(child: SelectableText(error!));
    if (f == null) {
      return const ColoredBox(
        color: wash,
        child: Center(child: CircularProgressIndicator()),
      );
    }
    final a = f.axes;
    final t = f.time;
    final exchange = f.alarm == null ? job.exchange(t) : null;
    final flip = f.alarm == null ? job.activeFlip(t) : null;
    final scan = a[9] > 0;
    final limit = a[9] - 1;
    final run = job.rotation(t);
    final passage = job.passageLabel(run);
    // The timeline alone also includes air cutting. Use the sampled machine
    // velocities and the engine's rolling stock removal rate for engagement.
    final cutting =
        run?.joint == true &&
        a.length >= 53 &&
        a[18] > .01 &&
        a[14] > .01 &&
        a[48].abs() > 1e-6 &&
        a[49].abs() > 1e-6 &&
        a[50].abs() > 1e-6 &&
        a[51].abs() > 1e-6 &&
        a[52].abs() > 1e-6;
    final title = f.alarm != null
        ? '干涉停机'
        : inspecting
        ? '防护门未闭合'
        : t >= job.duration
        ? job.isRotaryExample && job.hasTarget && !showTool
              ? '加工完成 · 实际去料结果'
              : '程序结束'
        : exchange?.phase(t) ??
              flip?.phase(t) ??
              (cutting ? '五轴切削' : run?.label) ??
              motion(a[15]);
    final depth = (job.setup['height'] as num).toDouble();
    final tool = a[12] < 0 ? null : job.tool(a[12].toInt());
    final mounted = tool == null ? '空主轴' : "T${tool['id']}";
    final panel = BoxDecoration(
      color: const Color(0xff171b21),
      borderRadius: BorderRadius.circular(3),
      border: Border.all(color: line),
    );
    return LayoutBuilder(
      builder: (context, box) {
        final w = box.maxWidth, h = box.maxHeight;
        final inset = (w * .236).clamp(152.0, 264.0);
        final tip = Offset(a[7] * w, a[8] * h);
        final left = tip.dx > w * .6 ? tip.dx - 212 : tip.dx + 40;
        final tag = Offset(left, tip.dy - 49);
        final tagVisible =
            exchange == null &&
            flip == null &&
            !wide &&
            !job.isRotaryExample &&
            showTool &&
            t < job.duration &&
            f.alarm == null &&
            left > 0 &&
            left + 174 < w &&
            tip.dy > 125 &&
            tip.dy < h - 15 &&
            tip.dx > 0 &&
            tip.dx < w;
        return Stack(
          fit: StackFit.expand,
          children: [
            if (showSurface) surfaceView(f, false, mainTextureId: mainTextureId),
            Positioned(
              left: 18,
              top: 18,
              child: Container(
                decoration: panel,
                padding: const EdgeInsets.fromLTRB(13, 10, 15, 10),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Row(
                      children: [
                        dot(
                          f.alarm != null
                              ? danger
                              : flip != null
                              ? amber
                              : cutting || t >= job.duration
                              ? aqua
                              : blue,
                        ),
                        const SizedBox(width: 8),
                        Text(title, style: label(size: 13, bold: true)),
                      ],
                    ),
                    const SizedBox(height: 5),
                    Text(
                      exchange != null
                          ? '$mounted  ·  L${a[11].toInt()}${liveExchange ? "  ·  1×" : ""}'
                          : flip != null
                          ? '工序 1 背面 → 工序 2 正面  ·  ${numText(flip.angleDeg(t), 0)}° / 180°'
                          : 'G54  ·  $mounted  ·  L${a[11].toInt()}',
                      style: label(number: true, color: muted, size: 11),
                    ),
                    if ((wide || run != null || job.isRotaryExample) &&
                        f.alarm == null &&
                        exchange == null &&
                        !scan &&
                        w > 460 &&
                        h > 300) ...[
                      const SizedBox(height: 6),
                      Text(
                        'A ${numText(a[3], 2)}°   C ${numText(a[4], 2)}°',
                        style: label(number: true, color: aqua, size: 12),
                      ),
                      if (passage != null && h > 390) ...[
                        const SizedBox(height: 5),
                        Text(
                          passage,
                          style: label(bold: true, color: ink, size: 12),
                        ),
                      ],
                      if (job.isRotaryExample && h > 360) ...[
                        const SizedBox(height: 4),
                        Text(
                          '去料率  ${numText(a[18], 1)} cm³/min',
                          style: label(number: true, color: muted, size: 11),
                        ),
                      ],
                    ],
                  ],
                ),
              ),
            ),
            Positioned(
              top: 16,
              right: 16,
              child: controlTooltip(
                message: '俯视图',
                child: InkWell(
                  onTap: onTop,
                  child: CustomPaint(
                    size: const Size(67, 69),
                    painter: Cube(a[5]),
                  ),
                ),
              ),
            ),
            if (f.alarm != null)
              Positioned(
                top: 92,
                left: 18,
                right: 18,
                child: Container(
                  decoration: BoxDecoration(
                    color: const Color(0xff3a191c),
                    borderRadius: BorderRadius.circular(3),
                    border: Border.all(color: danger),
                  ),
                  padding: const EdgeInsets.all(13),
                  child: Row(
                    children: [
                      const Icon(Icons.warning_amber_rounded, color: danger),
                      const SizedBox(width: 10),
                      Expanded(
                        child: Text(
                          '第 ${f.alarm!['line']} 行   ${f.alarm!['reason']}。已在接触前停止，请修改程序或装夹。',
                          style: label(color: danger, bold: true),
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            if (tagVisible) ...[
              IgnorePointer(child: CustomPaint(painter: Leader(tip, tag))),
              Positioned(
                left: tag.dx,
                top: tag.dy,
                child: IgnorePointer(
                  child: Container(
                    decoration: panel,
                    width: 174,
                    height: 24,
                    alignment: Alignment.center,
                    child: Text(
                      'X ${numText(a[0], 1)}  Y ${numText(a[1], 1)}  Z ${numText(a[2], 1)}',
                      style: label(number: true, bold: true, size: 10.5),
                    ),
                  ),
                ),
              ),
            ],
            if (scan && f.alarm == null && h > 410)
              Positioned(
                left: 18,
                top: 98,
                child: Container(
                  decoration: panel,
                  padding: const EdgeInsets.all(12),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        a[9] > 1 ? '余量 · mm' : '高度 · mm',
                        style: label(bold: true, size: 11),
                      ),
                      const SizedBox(height: 10),
                      Row(
                        children: [
                          Container(
                            width: 10,
                            height: 126,
                            decoration: const BoxDecoration(
                              gradient: LinearGradient(
                                begin: Alignment.topCenter,
                                end: Alignment.bottomCenter,
                                colors: [
                                  Colors.red,
                                  Colors.amber,
                                  aqua,
                                  Colors.teal,
                                  Color(0xff234ce1),
                                ],
                              ),
                            ),
                          ),
                          const SizedBox(width: 8),
                          SizedBox(
                            height: 130,
                            child: Column(
                              mainAxisAlignment: MainAxisAlignment.spaceBetween,
                              children: [
                                for (final v
                                    in a[9] > 1
                                        ? [
                                            '≥+${numText(limit, 2)}',
                                            '+${numText(limit / 2, 3)}',
                                            '0',
                                            '-${numText(limit / 2, 3)}',
                                            '≤-${numText(limit, 2)}',
                                          ]
                                        : [
                                            for (int i = 0; i < 5; i++)
                                              numText(-depth * i / 4, 1),
                                          ])
                                  Text(v, style: label(size: 11, number: true)),
                              ],
                            ),
                          ),
                        ],
                      ),
                    ],
                  ),
                ),
              ),
            if (flip != null && exchange == null && w > 540 && h > 220)
              Positioned(
                top: 18,
                left: 256,
                right: 98,
                child: Align(
                  alignment: Alignment.topCenter,
                  child: Container(
                    decoration: BoxDecoration(
                      color: const Color(0xf0221c14),
                      borderRadius: BorderRadius.circular(4),
                      border: Border.all(color: amber),
                    ),
                    padding: const EdgeInsets.fromLTRB(12, 7, 10, 7),
                    child: Row(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        Transform.rotate(
                          angle: flip.angleDeg(t) * math.pi / 180.0,
                          child: const Icon(
                            Icons.flip_camera_android_rounded,
                            size: 16,
                            color: amber,
                          ),
                        ),
                        const SizedBox(width: 8),
                        Flexible(
                          child: Text(
                            flip.guided
                                ? '双侧夹爪翻面  ·  背面 → 正面'
                                : '翻面提示：工件绕 X 轴翻转 180°（背面 → 正面）',
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: label(size: 12, bold: true, color: amber),
                          ),
                        ),
                        const SizedBox(width: 10),
                        Container(
                          padding: const EdgeInsets.symmetric(
                            horizontal: 6,
                            vertical: 2,
                          ),
                          decoration: BoxDecoration(
                            color: const Color(0x33f59e0b),
                            borderRadius: BorderRadius.circular(3),
                          ),
                          child: Text(
                            '${numText(flip.angleDeg(t), 0)}°',
                            style: label(
                              size: 11,
                              bold: true,
                              number: true,
                              color: amber,
                            ),
                          ),
                        ),
                        if (onChangeTime != null) ...[
                          const SizedBox(width: 8),
                          InkWell(
                            onTap: () => onChangeTime!(flip.end),
                            child: Padding(
                              padding: const EdgeInsets.symmetric(
                                horizontal: 5,
                                vertical: 2,
                              ),
                              child: Text(
                                '跳过',
                                style: label(size: 11, bold: true, color: aqua),
                              ),
                            ),
                          ),
                        ],
                      ],
                    ),
                  ),
                ),
              ),
            if (exchange != null && h > 225 && w > 324)
              Positioned(
                left: 16,
                bottom: 18,
                width: math.min(
                  360,
                  w -
                      32 -
                      (detail && showTool && w > 510 && h > 300
                          ? inset + 18
                          : 0),
                ),
                child: _ChangeStrip(job, exchange, t, onChangeTime),
              )
            else if (flip != null && h > 250 && w > 324)
              Positioned(
                left: 16,
                bottom: 18,
                width: math.min(
                  372,
                  w -
                      32 -
                      (detail && showTool && w > 510 && h > 300
                          ? inset + 18
                          : 0),
                ),
                child: _FlipStrip(flip, t, onChangeTime),
              )
            else
              Positioned(
                left: 21,
                bottom: 24,
                child: CustomPaint(
                  size: const Size(93, 93),
                  painter: Triad(a[5], a[6]),
                ),
              ),
            if (detail &&
                showTool &&
                h > 300 &&
                w > (exchange == null ? 400 : 510))
              Positioned(
                right: 18,
                bottom: 18,
                width: inset,
                child: Container(
                  clipBehavior: Clip.antiAlias,
                  decoration: panel,
                  child: Column(
                    children: [
                      Padding(
                        padding: const EdgeInsets.fromLTRB(9, 5, 7, 5),
                        child: Row(
                          children: [
                            const Icon(Icons.videocam_outlined, size: 15),
                            const SizedBox(width: 5),
                            Text(
                              exchange == null ? '刀尖视角' : '刀柄交接',
                              style: label(size: 11, bold: true),
                            ),
                            const Spacer(),
                            dot(aqua),
                            const SizedBox(width: 5),
                            Text(
                              '局部',
                              style: label(color: aqua, size: 10, number: true),
                            ),
                            const SizedBox(width: 9),
                            InkWell(
                              onTap: onDetail,
                              child: const Icon(
                                Icons.close,
                                size: 14,
                                color: muted,
                              ),
                            ),
                          ],
                        ),
                      ),
                      AspectRatio(
                        aspectRatio: 16 / 9,
                        child: surfaceView(
                          f,
                          true,
                          detailTextureId: detailTextureId,
                        ),
                      ),
                    ],
                  ),
                ),
              ),
          ],
        );
      },
    );
  }
}

class _ChangeStrip extends StatelessWidget {
  const _ChangeStrip(this.job, this.change, this.time, this.seek);
  final Job job;
  final ToolExchange change;
  final double time;
  final ValueChanged<double>? seek;
  @override
  Widget build(BuildContext context) {
    final phase = change.index(time);
    final old = job.tool(change.old), next = job.tool(change.next);
    final points = [change.start, ...change.edges, change.end];
    return Container(
      decoration: BoxDecoration(
        color: const Color(0xf0181d22),
        border: Border.all(color: line),
        borderRadius: BorderRadius.circular(5),
      ),
      padding: const EdgeInsets.fromLTRB(13, 10, 13, 7),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              const Icon(Icons.change_circle_outlined, size: 17, color: aqua),
              const SizedBox(width: 8),
              Expanded(
                child: Text(
                  'T${old['id']} → T${next['id']}',
                  style: label(bold: true, size: 15, number: true),
                ),
              ),
              Text(
                '刀位 ${change.from + 1} → ${change.to + 1}',
                style: label(size: 12, color: muted),
              ),
            ],
          ),
          const SizedBox(height: 7),
          Row(
            children: List.generate(
              10,
              (i) => Expanded(
                child: Tooltip(
                  message: '定位到${ToolExchange.phases[i]}',
                  child: InkWell(
                    onTap: seek == null
                        ? null
                        : () => seek!((points[i] + points[i + 1]) / 2),
                    child: Padding(
                      padding: const EdgeInsets.symmetric(
                        horizontal: 1.5,
                        vertical: 7,
                      ),
                      child: Container(
                        height: 4,
                        color: i < phase
                            ? blue
                            : i == phase
                            ? aqua
                            : line,
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
          Row(
            children: [
              Expanded(
                child: Text(
                  '${phase + 1}/10  ${change.phase(time)}',
                  style: label(size: 12, bold: true, color: aqua),
                  overflow: TextOverflow.ellipsis,
                ),
              ),
              Text(
                '${numText(time - change.start, 1)} / ${numText(change.end - change.start, 1)} s',
                style: label(number: true, color: muted, size: 11),
              ),
            ],
          ),
          if (seek != null)
            SliderTheme(
              data: SliderTheme.of(context).copyWith(
                trackHeight: 2,
                overlayShape: SliderComponentShape.noOverlay,
                thumbShape: const RoundSliderThumbShape(enabledThumbRadius: 5),
              ),
              child: SizedBox(
                height: 24,
                child: Slider(
                  value: time,
                  min: change.start,
                  max: change.end,
                  activeColor: aqua,
                  onChanged: (t) =>
                      seek!(t.clamp(change.start, change.end - .000001)),
                ),
              ),
            ),
        ],
      ),
    );
  }
}

class _FlipStrip extends StatelessWidget {
  const _FlipStrip(this.flip, this.time, this.seek);
  final WorkpieceFlip flip;
  final double time;
  final ValueChanged<double>? seek;

  @override
  Widget build(BuildContext context) {
    final phase = flip.phaseIndex(time);
    final angle = flip.angleDeg(time);
    final lift = flip.liftFactor(time);
    return Container(
      decoration: BoxDecoration(
        color: const Color(0xf0181d22),
        border: Border.all(color: amber.withValues(alpha: 0.7)),
        borderRadius: BorderRadius.circular(5),
      ),
      padding: const EdgeInsets.fromLTRB(13, 10, 13, 7),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              Transform.rotate(
                angle: angle * math.pi / 180.0,
                child: const Icon(
                  Icons.flip_camera_android_rounded,
                  size: 17,
                  color: amber,
                ),
              ),
              const SizedBox(width: 8),
              Expanded(
                child: Text(
                  '工序 1 背面 → 工序 2 正面',
                  style: label(bold: true, size: 14),
                  overflow: TextOverflow.ellipsis,
                ),
              ),
              Text(
                '绕 X 轴 ${numText(angle, 0)}°',
                style: label(size: 12, color: amber, bold: true, number: true),
              ),
            ],
          ),
          const SizedBox(height: 8),
          Container(
            height: 46,
            decoration: BoxDecoration(
              color: const Color(0xff101419),
              borderRadius: BorderRadius.circular(3),
              border: Border.all(color: line),
            ),
            child: CustomPaint(
              painter: _FlipDiagramPainter(lift: lift, angleDeg: angle),
            ),
          ),
          const SizedBox(height: 6),
          Row(
            children: List.generate(
              5,
              (i) => Expanded(
                child: Tooltip(
                  message: '定位到${flip.stageName(i)}',
                  child: InkWell(
                    onTap: seek == null
                        ? null
                        : () => seek!(flip.stageMidTime(i)),
                    child: Padding(
                      padding: const EdgeInsets.symmetric(
                        horizontal: 2,
                        vertical: 6,
                      ),
                      child: Container(
                        height: 4,
                        color: i < phase
                            ? aqua
                            : i == phase
                            ? amber
                            : line,
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
          Row(
            children: [
              Expanded(
                child: Text(
                  '${phase + 1}/5  ${flip.phase(time)}',
                  style: label(size: 12, bold: true, color: amber),
                  overflow: TextOverflow.ellipsis,
                ),
              ),
              Text(
                '${numText(time - flip.start, 1)} / ${numText(flip.duration, 1)} s',
                style: label(number: true, color: muted, size: 11),
              ),
            ],
          ),
          if (seek != null)
            SliderTheme(
              data: SliderTheme.of(context).copyWith(
                trackHeight: 2,
                overlayShape: SliderComponentShape.noOverlay,
                thumbShape: const RoundSliderThumbShape(enabledThumbRadius: 5),
              ),
              child: SizedBox(
                height: 24,
                child: Slider(
                  value: time.clamp(flip.start, flip.end),
                  min: flip.start,
                  max: flip.end,
                  activeColor: amber,
                  onChanged: (t) =>
                      seek!(t.clamp(flip.start, flip.end - .000001)),
                ),
              ),
            ),
        ],
      ),
    );
  }
}

class _FlipDiagramPainter extends CustomPainter {
  const _FlipDiagramPainter({required this.lift, required this.angleDeg});
  final double lift;
  final double angleDeg;

  @override
  void paint(Canvas canvas, Size size) {
    final cx = size.width * 0.5;
    final baseY = size.height - 9.0;

    // Stationary fixture / bonded base plate
    final basePaint = Paint()..color = const Color(0xff2c3440);
    canvas.drawRRect(
      RRect.fromRectAndRadius(
        Rect.fromCenter(center: Offset(cx, baseY + 3), width: 116, height: 6),
        const Radius.circular(1.5),
      ),
      basePaint,
    );

    // Subtle elevation guide when lifted
    final liftPx = lift * 16.0;
    final partCenterY = baseY - 6.0 - liftPx;
    if (lift > 0.05) {
      final guide = Paint()
        ..color = amber.withValues(alpha: 0.45)
        ..strokeWidth = 1.0;
      canvas.drawLine(Offset(cx, baseY), Offset(cx, partCenterY + 6), guide);
    }

    // Rotating workpiece cross-section (amber = 背面/Op1, aqua = 正面/Op2)
    canvas.save();
    canvas.translate(cx, partCenterY);
    canvas.rotate(angleDeg * math.pi / 180.0);
    final body = Rect.fromCenter(center: Offset.zero, width: 78, height: 10);
    canvas.drawRRect(
      RRect.fromRectAndRadius(body, const Radius.circular(2)),
      Paint()..color = const Color(0xff8e99a6),
    );
    // Top face before flip = Op1 Back (amber); bottom face before flip = Op2 Front (aqua)
    canvas.drawRect(Rect.fromLTWH(-39, -5, 78, 3.2), Paint()..color = amber);
    canvas.drawRect(Rect.fromLTWH(-39, 1.8, 78, 3.2), Paint()..color = aqua);
    // X-axis pivot dot at center
    canvas.drawCircle(Offset.zero, 2.2, Paint()..color = ground);
    canvas.restore();

    // Left / right legend markers
    final dotR = 3.0;
    canvas.drawCircle(
      Offset(14, size.height * 0.34),
      dotR,
      Paint()..color = amber,
    );
    canvas.drawCircle(
      Offset(14, size.height * 0.68),
      dotR,
      Paint()..color = aqua,
    );
    _paintMiniLabel(canvas, '背面', Offset(22, size.height * 0.34 - 6), amber);
    _paintMiniLabel(canvas, '正面', Offset(22, size.height * 0.68 - 6), aqua);
    _paintMiniLabel(
      canvas,
      angleDeg < 90 ? '工序 1' : '工序 2',
      Offset(size.width - 46, size.height * 0.5 - 6),
      angleDeg < 90 ? amber : aqua,
    );
  }

  void _paintMiniLabel(Canvas c, String text, Offset pos, Color color) {
    final tp = TextPainter(
      text: TextSpan(
        text: text,
        style: TextStyle(
          color: color,
          fontSize: 10,
          fontWeight: FontWeight.w600,
        ),
      ),
      textDirection: TextDirection.ltr,
    )..layout();
    tp.paint(c, pos);
    tp.dispose();
  }

  @override
  bool shouldRepaint(_FlipDiagramPainter old) =>
      (old.lift - lift).abs() > 1e-3 || (old.angleDeg - angleDeg).abs() > 0.1;
}

class Camera extends CustomPainter {
  final ui.Image image;
  final bool detail;
  Camera(this.image, this.detail);
  @override
  void paint(Canvas c, Size s) {
    final h = image.height - 216.0;
    final src = detail
        ? Rect.fromLTWH(0, h, 384, 216)
        : Rect.fromLTWH(0, 0, image.width.toDouble(), h);
    c.drawImageRect(
      image,
      src,
      Offset.zero & s,
      Paint()..filterQuality = FilterQuality.low,
    );
  }

  @override
  bool shouldRepaint(Camera old) => image != old.image || detail != old.detail;
}

class Leader extends CustomPainter {
  final Offset point, labelPoint;
  Leader(this.point, this.labelPoint);
  @override
  void paint(Canvas c, Size s) {
    final p = Paint()
      ..color = const Color(0xff338889)
      ..strokeWidth = 1.2
      ..style = PaintingStyle.stroke;
    final end = labelPoint + Offset(point.dx > labelPoint.dx ? 174 : 0, 12);
    c.drawCircle(point, 4, p);
    c.drawPath(
      Path()
        ..moveTo(point.dx, point.dy - 4)
        ..lineTo(end.dx + (point.dx > end.dx ? 14 : -14), end.dy)
        ..lineTo(end.dx, end.dy),
      p,
    );
  }

  @override
  bool shouldRepaint(Leader old) =>
      old.point != point || old.labelPoint != labelPoint;
}

final _cachedTextPainters = <(String, int), TextPainter>{};
void paintText(Canvas c, Offset o, String text, Color color) {
  final key = (text, color.toARGB32());
  final painter = _cachedTextPainters.putIfAbsent(
    key,
    () => TextPainter(
      textDirection: TextDirection.ltr,
      text: TextSpan(
        text: text,
        style: label(size: 10, bold: true, color: color, number: true),
      ),
    )..layout(),
  );
  painter.paint(c, o - Offset(painter.width / 2, painter.height / 2));
}

class Triad extends CustomPainter {
  final double yaw, pitch;
  Triad(this.yaw, this.pitch);
  @override
  void paint(Canvas c, Size s) {
    final center = s.center(Offset.zero);
    final p = Paint()..strokeWidth = 2;
    final sin = math.sin(yaw), cos = math.cos(yaw);
    final dirs = [
      Offset(cos, math.sin(pitch) * sin),
      Offset(sin, -math.sin(pitch) * cos),
      Offset(0, -math.cos(pitch)),
    ];
    for (int k = 0; k < 3; k++) {
      final dir = dirs[k];
      final tip = center + dir * 33;
      final color = axisColors[k];
      c.drawLine(center, tip, p..color = color);
      c.drawCircle(tip, 2.6, p);
      final location = center + dir * 44;
      c.drawCircle(location, 7, p..color = ground);
      paintText(c, location, 'XYZ'[k], color);
    }
  }

  @override
  bool shouldRepaint(Triad old) => old.yaw != yaw || old.pitch != pitch;
}

class Cube extends CustomPainter {
  final double yaw;
  Cube(this.yaw);
  @override
  void paint(Canvas c, Size s) {
    final p = Paint()
      ..color = muted
      ..strokeWidth = .8;
    c.drawCircle(
      const Offset(33, 34),
      32,
      p
        ..style = PaintingStyle.stroke
        ..color = line,
    );
    c.drawArc(
      const Rect.fromLTWH(1, 2, 64, 64),
      yaw - 1.8,
      .52,
      false,
      p
        ..color = blue
        ..strokeWidth = 2.2,
    );
    for (int j = 0; j < 3; j++) {
      final path = switch (j) {
        0 =>
          Path()
            ..moveTo(10, 23)
            ..lineTo(33, 12)
            ..lineTo(56, 23)
            ..lineTo(33, 34)
            ..close(),
        1 =>
          Path()
            ..moveTo(10, 23)
            ..lineTo(33, 34)
            ..lineTo(33, 57)
            ..lineTo(10, 46)
            ..close(),
        _ =>
          Path()
            ..moveTo(33, 34)
            ..lineTo(56, 23)
            ..lineTo(56, 46)
            ..lineTo(33, 57)
            ..close(),
      };
      c.drawPath(
        path,
        p
          ..style = PaintingStyle.fill
          ..color = [wash, ground, const Color(0xff373d45)][j],
      );
      c.drawPath(
        path,
        p
          ..style = PaintingStyle.stroke
          ..color = muted
          ..strokeWidth = .8,
      );
    }
    paintText(c, const Offset(33, 23), '俯视', ink);
  }

  @override
  bool shouldRepaint(Cube old) => yaw != old.yaw;
}

/// Project the measured stock points in exactly the same camera as wgpu.
class DimensionOverlay extends CustomPainter {
  final List<double> axes;
  final Json? start;
  final Json end;
  DimensionOverlay(this.axes, this.start, this.end);
  Offset? project(Json point, Size size) {
    final x = point['xy'][0] as num,
        y = point['xy'][1] as num,
        z = (point['z'] ?? 0) as num;
    double row(int j) =>
        axes[32 + j] * x + axes[36 + j] * y + axes[40 + j] * z + axes[44 + j];
    final w = row(3);
    if (w <= 0) return null;
    return Offset(
      size.width * (1 + row(0) / w) / 2,
      size.height * (1 - row(1) / w) / 2,
    );
  }

  @override
  void paint(Canvas canvas, Size size) {
    if (axes.length < 48) return;
    final a = start == null ? null : project(start!, size);
    final b = project(end, size);
    if (b == null) return;
    void mark(Offset pos, String name, Color color) {
      canvas.drawCircle(pos, 7, Paint()..color = ground);
      canvas.drawCircle(pos, 4, Paint()..color = color);
      canvas.drawCircle(pos, 1.6, Paint()..color = ground);
      final origin = pos + const Offset(10, -20);
      final painter = TextPainter(
        text: TextSpan(
          text: name,
          style: label(size: 12, bold: true, number: true, color: color),
        ),
        textDirection: TextDirection.ltr,
      )..layout();
      canvas.drawRect(
        (origin & painter.size).inflate(3),
        Paint()..color = ground,
      );
      painter.paint(canvas, origin);
    }

    if (a != null) {
      canvas.drawLine(
        a,
        b,
        Paint()
          ..color = ground
          ..strokeWidth = 3.5,
      );
      canvas.drawLine(
        a,
        b,
        Paint()
          ..color = accent
          ..strokeWidth = 1.5,
      );
      mark(a, 'A', aqua);
    }
    mark(b, a == null ? 'A' : 'B', a == null ? aqua : accent);
  }

  @override
  bool shouldRepaint(DimensionOverlay old) =>
      old.axes != axes || old.start != start || old.end != end;
}
