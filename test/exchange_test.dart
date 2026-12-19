import 'package:cnc/engine.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  final job = Job({
    'code': 'T42 M6',
    'total': 1200,
    'changes': [
      {
        'line': 1,
        'start': 100.0,
        'end': 110.0,
        'old': 0,
        'new': 1,
        'from': 0,
        'to': 1,
        'edges': [
          101.0,
          102.0,
          103.0,
          104.0,
          105.0,
          106.0,
          107.0,
          108.0,
          109.0,
        ],
      },
    ],
  }, '换刀');
  test('1024×播放先停在换刀入口，按实际换刀时间走完才恢复倍率', () {
    expect(job.advance(99, .05, 1024), 100);
    expect(job.advance(100, .05, 1024), 100.05);
    expect(job.advance(105, .05, .25), 105.0125);
    expect(job.advance(109.99, .05, 32), 110);
    expect(job.advance(110, .05, 1024), closeTo(161.2, 1e-6));
    expect(job.exchange(105.1)?.phase(105.1), '刀盘转位');
    expect(job.exchange(110), isNull);
    expect(job.exchange(99), isNull);
    expect(job.exchange(100)?.phase(100), '停转与退刀');
    expect(job.advance(99, .05, 1024, observe: false), closeTo(150.2, 1e-6));
  });
}
