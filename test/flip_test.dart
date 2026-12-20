import 'dart:ui' as ui;
import 'package:cnc/engine.dart';
import 'package:cnc/viewport.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

Job _flipJob() => Job({
  'code': 'G0 Z25\nAXIS_FLIP_X\nG0 Z25\nM30\n',
  'total': 200.0,
  'flip': 130.0,
  'flip_window': {'start': 100.0, 'end': 130.0, 'line': 2},
  'changes': const [],
  'lines': const [
    [1, 0.0],
    [2, 100.0],
    [3, 130.0],
  ],
  'cols': 64,
  'rows': 64,
  'setup': {
    'width': 66.0,
    'depth': 66.0,
    'height': 31.0,
    'round': true,
    'bonded': true,
    'material': 'brass',
    'tools': [
      {'id': 1, 'diameter': 6.0, 'length': 40.0, 'flute': 19.0, 'kind': 'flat'},
    ],
  },
}, '黄铜玫瑰');

void main() {
  test('WorkpieceFlip curve and Job.advance fast-forward pacing', () {
    final job = _flipJob();
    final flip = job.flipEvent;
    expect(flip, isNotNull);
    expect(flip!.start, 100.0);
    expect(flip.end, 130.0);
    expect(flip.angleDeg(100.0), closeTo(0.0, 1e-6));
    expect(flip.angleDeg(115.0), closeTo(90.0, 1e-6));
    expect(flip.angleDeg(130.0), closeTo(180.0, 1e-6));
    expect(flip.liftFactor(100.0), 0.0);
    expect(flip.liftFactor(115.0), 1.0);
    expect(flip.liftFactor(130.0), 0.0);
    expect(flip.phaseIndex(101.0), 0);
    expect(flip.phaseIndex(105.0), 1);
    expect(flip.phaseIndex(115.0), 2);
    expect(flip.phaseIndex(125.0), 3);
    expect(flip.phaseIndex(129.0), 4);

    // High-speed playback (512x) stops cleanly at flip start and paces inside flip.
    final enter = job.advance(95.0, 0.1, 512.0, observe: true);
    expect(enter, 100.0);
    final inside = job.advance(100.0, 1.0, 512.0, observe: true);
    expect(inside, closeTo(105.0, 1e-6));
  });

  testWidgets('MachiningView renders flip prompt banner and interactive HUD', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(1280, 760);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);

    final recorder = ui.PictureRecorder();
    ui.Canvas(recorder).drawRect(
      const Rect.fromLTWH(0, 0, 64, 280),
      ui.Paint()..color = const Color(0xff101418),
    );
    final img = await recorder.endRecording().toImage(64, 280);
    addTearDown(img.dispose);

    final job = _flipJob();
    double? sought;
    final axes = List<double>.filled(32, 0.0);
    axes[11] = 2; // line 2
    axes[15] = 8; // FLIP_X
    final frame = (
      image: img,
      axes: axes,
      time: 115.0,
      alarm: null,
      request: (64, 64, 115.0, 0.5, 0.5, 1.0, 0),
      serviceMs: 0.5,
    );

    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: MachiningView(
            job: job,
            frame: frame,
            showTool: true,
            detail: false,
            error: null,
            onChangeTime: (v) => sought = v,
            onTop: () {},
            onDetail: () {},
          ),
        ),
      ),
    );

    expect(find.textContaining('翻面提示：工件绕 X 轴翻转 180°'), findsOneWidget);
    expect(find.text('工序 1 背面 → 工序 2 正面'), findsOneWidget);
    expect(find.text('90°'), findsOneWidget);
    expect(find.text('3/5  绕 X 轴 180° 翻转'), findsOneWidget);

    await tester.tap(find.text('跳过'));
    expect(sought, 130.0);
  });
}
