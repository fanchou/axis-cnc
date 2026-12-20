import 'package:cnc/engine.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:cnc/rotary.dart';
import 'package:material_ui/material_ui.dart';

void main() {
  Job path() => Job({
    'code': 'G0 A30\nG1 X10 C90 F300',
    'total': 100.0,
    'timeline': {
      'runs': [
        [2.0, 2.2, 1, 1, 1, 0, 30.0, 0.0],
        [3.0, 5.0, 2, 2, 2, 1, 0.0, 90.0],
        [5.0, 6.0, 3, 3, 3, 1, 7.0, 25.0],
      ],
      'ranges': [
        [0.0, 30.0, 0.0],
        [30.0, 30.0, 90.0],
        [30.0, 49.0, 25.0],
      ],
    },
  }, '试切');
  test('示例库的六瓣冠轮在快进中依次展示六条联动刀路', () {
    final data = {
      'code': 'M30',
      'total': 90.0,
      'timeline': {
        'runs': [
          for (var i = 1; i <= 6; i++)
            [i * 10.0, i * 10.0 + 4, i, i, 3, 1, 70.0, 74.0],
        ],
      },
    };
    final crown = Job(data, '六瓣弧槽冠轮', exampleId: 24);
    for (var i = 1; i <= 6; i++) {
      final start = i * 10.0;
      expect(crown.advance(start - 0.5, .05, 64), start);
      expect(crown.advance(start, .05, 64), closeTo(start + .05, .001));
    }
    expect(
      crown.advance(29.5, .05, 64, rotary: RotaryMode.off),
      closeTo(32.7, .001),
    );
    expect(Job(data, '通用工程').advance(29.5, .05, 64), closeTo(32.7, .001));
  });
  test('十二流道的 48 次侧铣均从进刀开始播放，逐段标示加工面', () {
    final j = Job(
      {
        'code': 'M30',
        'total': 2400.0,
        'timeline': {
          'runs': [
            for (int i = 0; i < 48; i++)
              [
                i * 50.0,
                i * 50.0 + 40,
                2 * i + 1,
                2 * i + 2,
                3,
                1,
                22.0,
                108.0,
              ],
          ],
        },
      },
      '十二叶整体涡轮盘',
      exampleId: 25,
    );
    for (final (i, r) in j.rotations.indexed) {
      if (i > 0) expect(j.advance(r.start - .25, .05, 64), r.start);
      expect(j.advance(r.start, .05, 64) - r.start, inInclusiveRange(.25, 1.0));
      expect(j.advance(r.start, .05, 1), closeTo(r.start + .05, .001));
      expect(
        j.advance(r.start, .05, 64, focused: true),
        closeTo(r.start + .05, .001),
      );
      expect(j.passageLabel(r), contains('流道 ${i ~/ 4 + 1}/12'));
    }
    expect(j.passageLabel(j.rotations[2]), contains('侧面一'));
    expect(j.passageLabel(j.rotations[3]), contains('侧面二'));
  });
  test('重新打开涡轮盘工程时识别完整程序和翻面夹爪，单独的标题不会误识别', () {
    const code = '(十二叶整体涡轮盘 · 铝合金 Ø120 × 66 · 背面轴颈)\n';
    final data = {
      'code': '${code}AXIS_FLIP_X\n(第 12 流道 · 两层开粗与双侧精铣)\nM30\n',
      'setup': {
        'round': true,
        'bonded': true,
        'drive': {'riser_26': true, 'full_tilt': true},
      },
      'flip_window': {'start': 3.0, 'end': 33.0, 'line': 2},
    };
    final job = Job(data, '保存的加工工程.axis');
    expect(job.isBlisk, isTrue);
    expect(job.isRotaryExample, isTrue);
    expect(job.flipEvent!.phase(4), contains('夹爪'));
    expect(job.flipEvent!.phase(32), contains('退回'));
    expect(Job({...data, 'code': code}, '另一个工程').isBlisk, isFalse);
  });
  test('512 倍速必须在转位起点落帧，保护连续回转和五轴进给', () {
    final j = path();
    expect(j.advance(0, .02, 512), 2.0);
    expect(j.advance(2, .02, 512), lessThanOrEqualTo(2.02));
    expect(j.advance(2.2, .02, 512), 3.0);
    expect(j.advance(5, .02, 512), lessThanOrEqualTo(5.02));
    expect(j.advance(6, .02, 512), closeTo(16.24, .001));
  });
  test('长程序的高光模式不捕获全部重复行程，关闭后正常快进', () {
    final j = path();
    expect(j.focusRun!.first, 3);
    expect(j.nextRotation(2.2)!.first, 2);
    expect(
      j.advance(0, .02, 512, rotary: RotaryMode.off),
      closeTo(10.24, .00001),
    );
    expect(j.rotation(2.2), isNull);
    expect(j.rotation(3)!.label, 'C 轴回转进给');
  });
  testWidgets('轴运动观察可切换保护范围并跳转至连续联动', (tester) async {
    await tester.binding.setSurfaceSize(const Size(600, 430));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final j = path();
    AxisRun? picked;
    RotaryMode? changed;
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: RotaryPicker(
            j,
            0,
            RotaryMode.highlights,
            (v) => changed = v,
            (r) => picked = r,
          ),
        ),
      ),
    );
    expect(find.textContaining('30.00°–49.00°'), findsOneWidget);
    await tester.tap(find.text('每段'));
    await tester.pumpAndSettle();
    expect(changed, RotaryMode.all);
    await tester.tap(find.text('观看五轴联动'));
    await tester.pumpAndSettle();
    expect(picked, j.focusRun);
    expect(tester.takeException(), isNull);
  });
  test('验收报告只可定位到本程序已确认去料的五轴段', () {
    final j = path();
    const stats = {'start': 5.1, 'end': 5.2, 'line': 3, 'mm3': .003};
    expect(j.engagedRun(stats), j.focusRun);
    expect(j.engagedRun(null), isNull);
    expect(j.engagedRun({...stats, 'line': 1}), isNull);
    expect(j.engagedRun({...stats, 'mm3': 0}), isNull);
    expect(j.engagedRun({...stats, 'end': 6.2}), isNull);
    expect(
      j.engagedRun({...stats, 'start': 3.4, 'end': 3.6, 'line': 2}),
      isNull,
    );
  });
  test('仅匹配已复核的叶轮补切刀路才采用深腔近景', () {
    final j = path();
    final selected = j.focusRun!;
    final route = <String, dynamic>{
      'stages': [
        {'name': 'pivot'},
      ],
      'peak': {'start': 5.1, 'end': 5.2, 'line': 3, 'mm3': .003},
    };
    expect(rotationCamera(j, selected, true, route), (-2.6, 1.35, 3.4));
    expect(rotationCamera(j, selected, true, {'peak': route['peak']}), (
      .48,
      .43,
      1.32,
    ));
    expect(rotationCamera(j, j.rotation(3)!, true, route), (.48, .43, 1.32));
    expect(rotationCamera(j, selected, false, route), (.48, .4, 1.38));
  });
  test('慢速播放维持原速率', () {
    expect(path().advance(2.1, .02, .25), closeTo(2.105, 1e-6));
  });
}
