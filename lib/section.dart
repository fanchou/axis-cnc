import 'dart:math' as math;
import 'package:material_ui/material_ui.dart';
import 'engine.dart';
import 'panels.dart';

/// Interrogate one row of final Z intervals, without reducing it to a height map.
class SectionDialog extends StatefulWidget {
  const SectionDialog({
    super.key,
    required this.job,
    required this.solid,
    required this.read,
  });
  final Job job;
  final Json solid;
  final Future<Json> Function(Json) read;
  @override
  State<SectionDialog> createState() => _SectionDialogState();
}

class _SectionDialogState extends State<SectionDialog> {
  bool xz = true;
  late int x, y;
  Json? data;
  String? error;
  bool fetching = false;
  final zoom = TransformationController();
  int get cols => widget.job.info['cols'];
  int get rows => widget.job.info['rows'];
  int get count => xz ? rows : cols;
  int get index => xz ? y : x;
  int get cursor => xz ? x : y;
  String get plane => xz ? 'xz' : 'yz';
  String get fixedAxis => xz ? 'Y' : 'X';
  String get along => xz ? 'X' : 'Y';
  double pitch(int dim) => (widget.solid['step'][dim] as num).toDouble();
  void select(List point) {
    x = (point[0] / pitch(0) + cols / 2).floor().clamp(0, cols - 1);
    y = (point[1] / pitch(1) + rows / 2).floor().clamp(0, rows - 1);
    zoom.value = Matrix4.identity();
  }

  @override
  void initState() {
    super.initState();
    select(
      widget.solid['access']?['hidden_at'] ??
          widget.solid['over_at'] ??
          widget.solid['left_at'] ??
          [0, 0],
    );
    fetch();
  }

  @override
  void dispose() {
    zoom.dispose();
    super.dispose();
  }

  // Keep at most one native request in flight. While the slider moves,
  // discard obsolete replies and go straight to the last requested row.
  Future<void> fetch() async {
    if (fetching) return;
    fetching = true;
    while (mounted) {
      final (p, i) = (plane, index);
      if (data?['plane'] == p && data?['index'] == i) break;
      try {
        final row = await widget.read({
          'op': 'section',
          'plane': p,
          'index': i,
        });
        if (!mounted) return;
        if (p != plane || i != index) continue;
        setState(() {
          data = row;
          error = null;
        });
      } catch (e) {
        if (!mounted) return;
        if (p != plane || i != index) continue;
        setState(() {
          error = e.toString();
          data = null;
        });
      }
      break;
    }
    fetching = false;
  }

  void change(VoidCallback action) {
    setState(() {
      error = null;
      action();
    });
    fetch();
  }

  void move(int i) => change(() {
    if (xz) {
      y = i;
    } else {
      x = i;
    }
  });
  void mark(double pos) {
    setState(() {
      if (xz) {
        x = (pos * cols).floor().clamp(0, cols - 1);
      } else {
        y = (pos * rows).floor().clamp(0, rows - 1);
      }
    });
  }

  @override
  Widget build(BuildContext context) {
    final row = data;
    final current =
        row != null && row['plane'] == plane && row['index'] == index;
    final solid = widget.solid;
    final pos = (index + .5 - count / 2) * pitch(xz ? 1 : 0);
    final point = (cursor + .5 - (xz ? cols : rows) / 2) * pitch(xz ? 0 : 1);
    String total(List list) =>
        numText(list.fold<double>(0, (s, r) => s + r[1] - r[0]), 4);
    final sample = current ? row['columns'][cursor] : null;
    return Dialog(
      insetPadding: const EdgeInsets.all(14),
      backgroundColor: panel,
      shape: const RoundedRectangleBorder(),
      child: SizedBox(
        width: 1050,
        height: 650,
        child: LayoutBuilder(
          builder: (context, box) {
            final short = box.maxHeight < 500;
            return Padding(
              padding: EdgeInsets.all(short ? 8 : 18),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Row(
                    children: [
                      Expanded(
                        child: Text(
                          '实料剖面   /   ${widget.job.name}',
                          overflow: TextOverflow.ellipsis,
                          style: label(size: 16, bold: true),
                        ),
                      ),
                      IconButton(
                        tooltip: '重置缩放',
                        onPressed: () => zoom.value = Matrix4.identity(),
                        icon: const Icon(Icons.fit_screen),
                      ),
                      IconButton(
                        tooltip: '返回报告',
                        onPressed: () => Navigator.pop(context),
                        icon: const Icon(Icons.close),
                      ),
                    ],
                  ),
                  SingleChildScrollView(
                    scrollDirection: Axis.horizontal,
                    child: Row(
                      children: [
                        for (final p in [true, false])
                          TextButton(
                            onPressed: () => change(() {
                              xz = p;
                              zoom.value = Matrix4.identity();
                            }),
                            style: TextButton.styleFrom(
                              backgroundColor: xz == p ? accent : wash,
                              foregroundColor: xz == p ? ground : ink,
                            ),
                            child: Text(p ? 'XZ' : 'YZ'),
                          ),
                        const SizedBox(width: 12),
                        for (final (title, coord) in [
                          ('轴向遮挡', solid['access']?['hidden_at']),
                          ('最大余量', solid['left_at']),
                          ('最大缺料', solid['over_at']),
                          ('中心', [0, 0]),
                        ])
                          if (coord != null)
                            TextButton(
                              onPressed: () => change(() => select(coord)),
                              child: Text(title),
                            ),
                      ],
                    ),
                  ),
                  const SizedBox(height: 6),
                  Expanded(
                    child: ColoredBox(
                      color: ground,
                      child: Stack(
                        fit: StackFit.expand,
                        children: [
                          if (row != null && row['plane'] == plane)
                            Padding(
                              padding: const EdgeInsets.symmetric(
                                vertical: 22,
                                horizontal: 16,
                              ),
                              child: InteractiveViewer(
                                transformationController: zoom,
                                minScale: 1,
                                maxScale: 30,
                                constrained: true,
                                child: LayoutBuilder(
                                  builder: (context, c) {
                                    final aspect =
                                        (row['columns'] as List).length *
                                        row['pitch'] /
                                        (-row['floor']);
                                    final w = math.min(
                                      c.maxWidth,
                                      c.maxHeight * aspect,
                                    );
                                    return Center(
                                      child: SizedBox(
                                        width: w,
                                        height: w / aspect,
                                        child: GestureDetector(
                                          onTapDown: (e) =>
                                              mark(e.localPosition.dx / w),
                                          child: CustomPaint(
                                            painter: SectionPainter(
                                              row,
                                              cursor,
                                            ),
                                            size: Size.infinite,
                                          ),
                                        ),
                                      ),
                                    );
                                  },
                                ),
                              ),
                            ),
                          if (error != null)
                            Center(
                              child: Text(error!, style: label(color: danger)),
                            ),
                          if (!current && error == null)
                            const Align(
                              alignment: Alignment.topCenter,
                              child: LinearProgressIndicator(minHeight: 2),
                            ),
                          if (current)
                            Positioned(
                              top: 5,
                              left: 12,
                              child: IgnorePointer(
                                child: Text(
                                  '$fixedAxis  ${numText(pos, 4)} mm     /     $along  ${numText(point, 4)} mm',
                                  style: label(number: true, color: aqua),
                                ),
                              ),
                            ),
                          if (!short)
                            Positioned(
                              bottom: 5,
                              right: 12,
                              child: IgnorePointer(
                                child: Text(
                                  '点击选列   ·   滚轮缩放   ·   拖动平移',
                                  style: label(color: muted, size: 11),
                                ),
                              ),
                            ),
                        ],
                      ),
                    ),
                  ),
                  Row(
                    children: [
                      SizedBox(
                        width: 115,
                        child: Text(
                          '$fixedAxis  ${numText(pos, 4)} mm',
                          style: label(number: true, size: 14),
                        ),
                      ),
                      IconButton(
                        tooltip: '上一层',
                        onPressed: index == 0 ? null : () => move(index - 1),
                        icon: const Icon(Icons.chevron_left),
                      ),
                      Expanded(
                        child: Slider(
                          min: 0,
                          max: math.max(count - 1, 1).toDouble(),
                          value: index.toDouble(),
                          onChanged: count > 1 ? (v) => move(v.round()) : null,
                        ),
                      ),
                      IconButton(
                        tooltip: '下一层',
                        onPressed: index + 1 >= count
                            ? null
                            : () => move(index + 1),
                        icon: const Icon(Icons.chevron_right),
                      ),
                      if (box.maxWidth > 600)
                        Text(
                          '${index + 1} / $count',
                          style: label(color: muted, number: true),
                        ),
                    ],
                  ),
                  SingleChildScrollView(
                    scrollDirection: Axis.horizontal,
                    child: Row(
                      children: [
                        for (final (c, k, v) in [
                          (
                            sectionSteel,
                            '实料',
                            sample != null ? '${sample[0].length} 层' : '—',
                          ),
                          (
                            amber,
                            '余料面积',
                            current
                                ? '${numText(row['extra_mm2'], 3)} mm²'
                                : '—',
                          ),
                          (
                            danger,
                            '缺料面积',
                            current
                                ? '${numText(row['missing_mm2'], 4)} mm²'
                                : '—',
                          ),
                          (
                            aqua,
                            '选中列余量 / 缺料',
                            sample != null
                                ? '${total(sample[1])} / ${total(sample[2])} mm'
                                : '—',
                          ),
                        ]) ...[
                          dot(c),
                          const SizedBox(width: 6),
                          Text('$k  $v', style: label(color: c)),
                          const SizedBox(width: 21),
                        ],
                      ],
                    ),
                  ),
                  if (!short) ...[
                    const SizedBox(height: 12),
                    Text(
                      '沿 Z 轴对比终态实料与 CAD 的全部区间。颜色包含公差内差值，面积按原始网格计算。',
                      style: label(size: 11, color: muted),
                    ),
                  ],
                ],
              ),
            );
          },
        ),
      ),
    );
  }
}

const sectionSteel = Color(0xffafc6d7);

class SectionPainter extends CustomPainter {
  const SectionPainter(this.row, this.cursor);
  final Json row;
  final int cursor;
  @override
  void paint(Canvas canvas, Size size) {
    final List columns = row['columns'];
    final w = size.width / columns.length,
        h = size.height / (row['floor'] as num);
    final paint = Paint()..isAntiAlias = false;
    final dy = 10 * h.abs();
    final dx = 10 * w / row['pitch'];
    paint.color = line;
    for (double y = 0; y < size.height; y += dy) {
      canvas.drawLine(Offset(0, y), Offset(size.width, y), paint);
    }
    for (double x = size.width / 2; x < size.width; x += dx) {
      canvas.drawLine(Offset(x, 0), Offset(x, size.height), paint);
      canvas.drawLine(
        Offset(size.width - x, 0),
        Offset(size.width - x, size.height),
        paint,
      );
    }
    for (int k = 0; k < 3; k++) {
      paint.color = const [sectionSteel, amber, danger][k];
      for (int i = 0; i < columns.length; i++) {
        for (final seg in columns[i][k]) {
          canvas.drawRect(
            Rect.fromLTRB(i * w, h * seg[1], (i + 1) * w, h * seg[0]),
            paint,
          );
        }
      }
    }
    paint.color = aqua;
    final x = (cursor + .5) * w;
    canvas.drawLine(
      Offset(x, 0),
      Offset(x, size.height),
      paint..strokeWidth = 1,
    );
  }

  @override
  bool shouldRepaint(SectionPainter old) =>
      old.row != row || old.cursor != cursor;
}
