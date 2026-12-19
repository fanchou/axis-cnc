import 'package:cnc/sampling.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('播放有余量才开启实时超采样，压力升高优先回到原分辨率', () {
    final q = ViewSampling();
    expect(q.live(896, 648), isFalse);
    for (int i = 0; i < 12; i++) {
      q.record(7, 1, compact: true);
    }
    expect(q.live(896, 648), isTrue);
    expect(q.live(2752, 1174), isFalse);
    expect(q.canRefine(1 << 26), isTrue);
    for (int i = 0; i < 4; i++) {
      q.record(28, 1, compact: true, enhanced: true);
    }
    expect(q.live(896, 648), isFalse);
    expect(q.motionSize(896, 648), (896, 648));
    q.mode = QualityMode.sharp;
    expect(q.live(896, 648), isTrue);
    q.mode = QualityMode.fast;
    expect(q.live(896, 648), isFalse);
  });
  test('超宽窗口保持行对齐并限制回读大小', () {
    final q = ViewSampling();
    for (final (w, h, d) in [
      (876.0, 634.0, 1.0),
      (2900.0, 1174.0, 1.0),
      (5120.0, 2160.0, 2.0),
      (620.0, 1800.0, 1.5),
    ]) {
      final (x, y) = q.size(w, h, d);
      expect(x % 64, 0);
      expect(x * y, lessThanOrEqualTo(3360000));
      expect((x / y - w / h).abs(), lessThan(.01));
    }
    expect(q.size(876, 634, 1), (896, 648));
  });
  test('连续慢帧才降档，长跳转与短抖动不改分辨率，恢复时有滞回', () {
    final q = ViewSampling();
    final max = q.size(2800, 1174, 1);
    void samples(int count, double ms, {double simulation = 1}) {
      for (int i = 0; i < count; i++) {
        q.record(ms, simulation);
      }
    }

    samples(8, 200, simulation: 190);
    samples(3, 27);
    expect(q.size(2800, 1174, 1, moving: true), max);
    samples(1, 27);
    final mid = q.size(2800, 1174, 1, moving: true);
    expect(mid.$1, lessThan(max.$1));
    expect(q.size(2800, 1174, 1), max);
    samples(20, 28);
    final floor = q.size(2800, 1174, 1, moving: true);
    expect(floor.$1, lessThan(mid.$1));
    expect(floor.$1, greaterThanOrEqualTo(max.$1 * .66));
    samples(10, 7);
    expect(q.size(2800, 1174, 1, moving: true), floor);
    samples(60, 7);
    expect(q.size(2800, 1174, 1, moving: true), max);
    samples(10, 26);
    q.mode = QualityMode.sharp;
    expect(q.size(2800, 1174, 1, moving: true), max);
  });
  test('测量、偏差和流畅模式不叠加采样，最多细化四轮', () {
    final q = ViewSampling();
    expect(q.canRefine(0), isTrue);
    expect(q.canRefine(8), isFalse);
    expect(q.canRefine(1 << 22), isFalse);
    expect(q.canRefine(4 << 23), isFalse);
    q.mode = QualityMode.fast;
    expect(q.canRefine(0), isFalse);
  });
}
