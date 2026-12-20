import 'package:material_ui/material_ui.dart';
import 'engine.dart';
import 'panels.dart';

/// The general tool-follow camera looks through a vane on this run.
/// Only use the line of sight verified for the matching program and setup.
(double, double, double) rotationCamera(
  Job job,
  AxisRun run,
  bool contact,
  Json? route,
) {
  if (!contact) return (.48, .4, 1.38);
  if (route?['stages'] case final List stages) {
    if (stages.any((s) => s['name'] == 'pivot') &&
        job.engagedRun(route?['peak'] as Json?) == run) {
      return (-2.6, 1.35, 3.4);
    }
  }
  return (.48, .43, 1.32);
}

class RotaryPicker extends StatefulWidget {
  final Job job;
  final double time;
  final RotaryMode mode;
  final ValueChanged<RotaryMode> onMode;
  final ValueChanged<AxisRun> onSelect;
  const RotaryPicker(
    this.job,
    this.time,
    this.mode,
    this.onMode,
    this.onSelect, {
    super.key,
  });
  @override
  State<RotaryPicker> createState() => _RotaryPickerState();
}

class _RotaryPickerState extends State<RotaryPicker> {
  late RotaryMode mode = widget.mode;
  bool all = false;
  @override
  Widget build(BuildContext context) {
    final j = widget.job;
    final best = j.focusRun;
    final rows = all ? j.rotations : j.highlights;
    final next = j.nextRotation(widget.time);
    final times = j.info['timeline']?['seconds'] as List?;
    return Material(
      color: panel,
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              children: [
                Expanded(
                  child: Text('A / C 轴观察', style: label(size: 17, bold: true)),
                ),
                for (final m in RotaryMode.values)
                  TextButton(
                    onPressed: () {
                      setState(() => mode = m);
                      widget.onMode(m);
                    },
                    style: TextButton.styleFrom(
                      foregroundColor: mode == m ? aqua : muted,
                      backgroundColor: mode == m ? wash : null,
                      minimumSize: const Size(48, 32),
                    ),
                    child: Text(['关键段', '每段', '关闭'][m.index]),
                  ),
              ],
            ),
            Text(switch (mode) {
              RotaryMode.highlights => '高速时自动放慢每类动作的首次和最长一段，结束后恢复原倍率。',
              RotaryMode.all =>
                j.isBlisk
                    ? '逐道展示开粗与两侧精铣。单独回放一段时最高 1 倍速。'
                    : '放慢所有旋转轴动作。密集精修程序播放时间会显著增加。',
              RotaryMode.off => '按所选倍率播放。点击下方任意一段可单独慢放。',
            }, style: label(color: muted, size: 12)),
            if (times != null)
              Padding(
                padding: const EdgeInsets.only(top: 8),
                child: Text(
                  '旋转用时 ${clockText((times[2] as num).toDouble())}　·　五轴联动 ${clockText((times[3] as num).toDouble())}',
                  style: label(color: aqua),
                ),
              ),
            if (best != null)
              Wrap(
                spacing: 8,
                children: [
                  FilledButton.icon(
                    onPressed: () => widget.onSelect(best),
                    icon: const Icon(Icons.play_arrow, size: 18),
                    label: Text('观看${best.label}'),
                  ),
                  if (next != null)
                    TextButton(
                      onPressed: () => widget.onSelect(next),
                      child: const Text('从当前位置找下一段'),
                    ),
                ],
              ),
            Row(
              children: [
                Expanded(
                  child: Text(
                    '${all ? '全部' : '关键'}动作　${rows.length} / ${j.rotations.length}',
                    style: label(color: muted),
                  ),
                ),
                if (j.rotations.length > j.highlights.length)
                  TextButton(
                    onPressed: () => setState(() => all = !all),
                    child: Text(all ? '仅看关键段' : '展开全部'),
                  ),
              ],
            ),
            const Divider(height: 8),
            Expanded(
              child: ListView.builder(
                key: ValueKey(all),
                itemCount: rows.length,
                itemBuilder: (context, i) {
                  final r = rows[i];
                  return ListTile(
                    dense: true,
                    contentPadding: EdgeInsets.zero,
                    leading: Icon(
                      r.joint ? Icons.threed_rotation : Icons.rotate_right,
                      color: r.joint ? aqua : amber,
                    ),
                    title: Text(
                      '${r.label}　L${r.first}–${r.last}',
                      style: label(bold: true),
                    ),
                    subtitle: Text(switch (r.travel) {
                      (final lo, final hi, final turn) when r.joint =>
                        'A ${numText(lo, 2)}°–${numText(hi, 2)}°   C 累计 ${numText(turn, 2)}°',
                      _ => 'ΔA ${numText(r.da, 2)}°   ΔC ${numText(r.dc, 2)}°',
                    }, style: label(color: muted, number: true)),
                    trailing: Text(
                      '${clockText(r.start)}\n${numText(r.duration, 3)} s',
                      textAlign: TextAlign.end,
                      style: label(number: true),
                    ),
                    onTap: () => widget.onSelect(r),
                  );
                },
              ),
            ),
            Text(
              '时间轴　橙 · 粗加工　绿 · 精修 / 补切　紫 · 换刀 / 翻面　黄 · 旋转轴',
              style: label(color: muted, size: 11),
            ),
          ],
        ),
      ),
    );
  }
}

class PhaseTrack extends CustomPainter {
  final Job job;
  const PhaseTrack(this.job);
  @override
  void paint(Canvas canvas, Size size) {
    if (size.width <= 48 || job.duration <= 0) return;
    final paint = Paint()..strokeWidth = 3;
    double at(num t) => 24 + (size.width - 48) * t / job.duration;
    final phases = job.info['timeline']?['phases'] as List? ?? const [];
    for (var i = 0; i < phases.length; i++) {
      final p = phases[i];
      final x = at(p[0]);
      if (p[1] == 'flip') {
        canvas.drawLine(
          Offset(x, 6),
          Offset(x, 20),
          paint..color = const Color(0xffbb9af7),
        );
        continue;
      }
      final end = i + 1 == phases.length ? job.duration : phases[i + 1][0];
      canvas.drawLine(
        Offset(x, 10),
        Offset(at(end), 10),
        paint..color = p[1] == 'rough' ? accent : aqua,
      );
    }
    for (final c in job.exchanges) {
      final x = at(c.start);
      canvas.drawLine(
        Offset(x, 6),
        Offset(x, 17),
        paint..color = const Color(0xffbb9af7),
      );
    }
    // Coalesce repeated strokes in one display column. NC is never decimated.
    int last = -1;
    for (final r in job.rotations) {
      final x = at(r.start).floor(), end = at(r.end).ceil();
      if (end <= last) continue;
      canvas.drawLine(
        Offset(x.toDouble(), 16),
        Offset(end.toDouble(), 16),
        paint..color = amber,
      );
      last = end;
    }
  }

  @override
  bool shouldRepaint(PhaseTrack old) => old.job != job;
}
