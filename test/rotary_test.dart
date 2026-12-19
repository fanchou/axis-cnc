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
    },
  }, '试切');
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
