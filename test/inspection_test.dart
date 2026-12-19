import 'package:cnc/diagnostics.dart';
import 'package:cnc/engine.dart';
import 'package:cnc/panels.dart';
import 'package:cnc/rest.dart';
import 'package:cnc/viewport.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  final a = <String, dynamic>{
    'xy': [0.0, 0.0],
    'z': 0.0,
    'grid_z': 0.0,
    'line': 0,
    'intervals': [
      [-10.0, 0.0],
    ],
  };
  final b = <String, dynamic>{
    'xy': [3.0, 4.0],
    'z': -3.0,
    'grid_z': -3.0,
    'line': 6,
    'intervals': [
      [-10.0, -3.0],
    ],
  };
  test('machine projection keeps both measurements anchored after zoom', () {
    final axes = List.filled(48, 0.0);
    axes[32] = axes[37] = 0.1;
    axes[47] = 1;
    final overlay = DimensionOverlay(axes, a, b);
    const size = Size(1000, 500);
    expect(overlay.project(a, size), const Offset(500, 250));
    expect(overlay.project(b, size), const Offset(650, 150));
    axes[32] = axes[37] = 0.2;
    expect(overlay.project(b, size)!.dx, 800);
  });
  testWidgets('pair of points gives signed height, distance and source line', (
    tester,
  ) async {
    int? selected;
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Center(
            child: PointPanel(
              point: b,
              base: a,
              close: () {},
              clear: () {},
              input: () {},
              locate: (line) => selected = line,
            ),
          ),
        ),
      ),
    );
    for (final str in ['-3.0000 mm', '5.0000 mm', '5.8310 mm']) {
      expect(find.text(str), findsOneWidget);
    }
    await tester.tap(find.textContaining('定位最后切削行'));
    expect(selected, 6);
  });
  Json report() => {
    'support': {'bodies': 1, 'jaws': 2, 'loose': 0, 'jaw_contacts': 2},
    'process': {
      'cut': 1.0,
      'rapid': 2.0,
      'air': 0.0,
      'tools': [],
      'line': 0,
      'ratio': 0.21,
      'peak_kw': 0.4,
      'peak_nm': 0.8,
      'curve': [0.1, 0.2, 0.21, 0.0],
    },
    'removed': 10.0,
    'time': 3.0,
    'deviation': [-0.01, 0.02, 1.0],
    'left_at': [1.0, 2.0],
    'profile': {
      'within': 12,
      'points': 12,
      'deep': 0,
      'high': 0,
      'rms': 0.005,
      'limits': {'over_mm': 0.02, 'left_mm': 0.05},
    },
  };
  test(
    'alarms, tolerance failures and loose parts cannot report a clear status',
    () {
      final r = report();
      expect(verdictColor(r), aqua);
      r['process']['ratio'] = 1.3;
      expect(verdict(r), '负载超限');
      r['support']['loose'] = 1;
      expect(verdict(r), '装夹待复核');
      r['refine'] = {
        'profile': {'points': 24, 'within': 23},
      };
      expect(verdict(r), '加密表面超差');
      expect(verdictColor(r), danger);
      r['alarm'] = {'line': 14};
      expect(verdict(r), '干涉停机');
    },
  );
  test('静挠度提示使用余量单位换算，和几何判定独立', () {
    final r = report();
    expect(flexWarning(r), isFalse);
    r['process']['flex_um'] = 50.0;
    expect(flexWarning(r), isFalse);
    r['process']['flex_um'] = 50.1;
    expect(flexWarning(r), isTrue);
    expect(verdictColor(r), aqua);
    r['profile'] = null;
    expect(flexWarning(r), isFalse);
  });
  test('a failed STEP probe overrides an otherwise clean grid', () {
    final r = report();
    r['step'] = {'failed': 1};
    expect(verdict(r), 'STEP 测点超差');
    expect(verdictColor(r), danger);
  });
  test('a sampled normal deviation flags a grid blind spot', () {
    final r = report();
    r['solid'] = {'available': true, 'passed': true};
    r['normal'] = {'measured': 610, 'high': 0, 'deep': 1, 'unresolved': 6};
    expect(verdict(r), '法向抽检超差');
    expect(verdictColor(r), danger);
    r['normal']['deep'] = 0;
    expect(verdict(r), '法向抽检待复核');
    expect(verdictColor(r), amber);
  });
  test('a side replay cannot be masked by a passing Z grid', () {
    final r = report();
    r['solid'] = {'available': true, 'passed': true};
    r['lateral'] = {
      'passed': false,
      'x': {'deep': 1},
      'y': {'deep': 0},
    };
    expect(verdict(r), '侧向缺料超差');
    expect(verdictColor(r), danger);
    r['lateral']['x']['deep'] = 0;
    expect(verdict(r), '侧向余量超差');
    r['lateral']['passed'] = true;
    expect(verdict(r), '三向网格达标');
    r['normal'] = {'measured': 48, 'unresolved': 1};
    expect(verdict(r), '法向抽检待复核');
  });
  test('a hidden rear slot fails even when the upper profile passes', () {
    final r = report();
    r['solid'] = {'available': true, 'passed': false, 'deep': 0, 'high': 64};
    expect(profileFailed(r), false);
    expect(verdict(r), '三维余量超差');
    expect(verdictColor(r), danger);
    r['solid']['high'] = 0;
    r['solid']['passed'] = true;
    expect(verdict(r), '当前网格达标');
    r['refine'] = {
      'solid': {'available': true, 'passed': false},
    };
    expect(verdict(r), '加密实体验收未通过');
    expect(verdictColor(r), danger);
    r['solid'] = {'available': false, 'passed': false};
    expect(verdict(r), '三维验收不可用');
  });
  test('局部缺料、翻面失稳、漏检都不能显示为达标', () {
    final r = report()
      ..['solid'] = {'available': true, 'passed': true}
      ..['lateral'] = {'passed': true}
      ..['qualified'] = false
      ..['adaptive'] = {'passed': false, 'high': 0, 'deep': 1};
    expect(verdict(r), '局部加密缺料超差');
    expect(verdictColor(r), danger);
    r['adaptive'] = {'passed': true, 'deep': 0, 'high': 0};
    r['transfer'] = {'passed': false};
    expect(verdict(r), '翻面装夹待复核');
    r.remove('transfer');
    r['unavailable'] = [
      {'check': 'refine', 'reason': '已达网格上限'},
    ];
    expect(verdict(r), '综合验收未完成');
    expect(verdictColor(r), amber);
    r['unavailable'] = [];
    r['qualified'] = true;
    expect(verdict(r), '综合抽检达标');
  });
  testWidgets('多方向联检强制双网格，编辑参数使结果失效', (tester) async {
    await tester.binding.setSurfaceSize(const Size(1050, 780));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final calls = <Json>[];
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: RestDialog(
            job: Job({
              'code': 'G0 Z10\nM30\n',
              'setup': {'tools': <Json>[], 'pitch': .25, 'height': 16},
            }, '工件'),
            solid: const {'residual_mm3': 30.0, 'high': 10},
            read: (r) async {
              calls.add(r);
              throw Exception('六个方向均不可达');
            },
          ),
        ),
      ),
    );
    final toggle = find.text('多方向自动补切');
    await tester.ensureVisible(toggle);
    await tester.tap(toggle);
    await tester.pumpAndSettle();
    await tester.tap(find.text('预演补切'));
    await tester.pumpAndSettle();
    expect(calls.single['op'], 'rest_auto');
    expect(calls.single['refine'], true);
    expect(find.textContaining('六个方向均不可达'), findsOneWidget);
    await tester.enterText(find.byKey(const ValueKey('rest-c')), '30');
    await tester.pumpAndSettle();
    expect(find.textContaining('六个方向均不可达'), findsNothing);
    final flow = find.text('随形变角精修');
    expect(flow, findsOneWidget);
    await tester.ensureVisible(flow);
    await tester.tap(flow);
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const ValueKey('rest-lead')), '7.5');
    await tester.tap(find.text('预演补切'));
    await tester.pumpAndSettle();
    expect(calls.last['flow']['lead'], 7.5);
    expect(calls.last['flow']['scallop'], .008);
    expect(calls.last['refine'], true);
  });
  testWidgets('叶轮用 T4 尺寸和分度角自动预演，导入毛坯禁用双网格', (tester) async {
    final calls = <Json>[];
    for (final custom in [false, true]) {
      final job = Job({
        'part': {'key': 'impeller'},
        'code': 'G0 Z10\nM30\n',
        'custom': custom,
        'setup': {'tools': <Json>[], 'pitch': .25, 'height': 39},
      }, '叶轮');
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: RestDialog(
              key: ValueKey(custom),
              job: job,
              solid: const {'residual_mm3': 500.0, 'high': 8},
              read: (r) async {
                calls.add(r);
                throw Exception('结束预演');
              },
              autoPreview: true,
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(calls.last['angle'], 22);
      expect(calls.last['c'], 60);
      expect(calls.last['diameter'], 2.7);
      expect(calls.last['holder'], 22);
      expect(calls.last['refine'], !custom);
      expect(find.text('同时校验加密网格'), custom ? findsNothing : findsOneWidget);
    }
    expect(calls.length, 2);
  });
  testWidgets('挠度限速预演允许取消和再次确认', (tester) async {
    await tester.binding.setSurfaceSize(const Size(570, 485));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final job = Job({
      'code': 'G0 Z10\nM30\n',
      'model': [48, 36, 16],
      'setup': {
        'height': 16,
        'pitch': .125,
        'tools': <Json>[],
        'drive': {'power_kw': 7.5, 'torque_nm': 18.0},
      },
    }, '球面凹模');
    final r = report();
    r['process'].addAll({
      'flex_um': 125.0,
      'flex_tool': 2,
      'flex_force_n': 2.0,
      'flex_line': 6,
      'energy_j': 20.0,
      'modulus_gpa': 600.0,
    });
    Object? accepted;
    Future<Json> engine(Json input) async {
      expect(input['op'], 'feed_plan');
      expect(input['limit_um'], 50.0);
      return {
        'feed_plan': true,
        'before_um': 125.0,
        'after_um': 45.0,
        'limit_um': 50.0,
        'old_seconds': 60.0,
        'new_seconds': 80.0,
        'changed': 7,
        'min_feed': 18.5,
        'first': 6,
        'code': 'REVISED',
      };
    }

    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Builder(
            builder: (context) => TextButton(
              onPressed: () async {
                accepted = await showDialog<Object>(
                  context: context,
                  builder: (_) => ReportDialog(job, r, readSection: engine),
                );
              },
              child: const Text('查看报告'),
            ),
          ),
        ),
      ),
    );
    Future<void> tap(String s) async {
      await tester.ensureVisible(find.text(s));
      await tester.pumpAndSettle();
      await tester.tap(find.text(s));
      await tester.pumpAndSettle();
    }

    await tap('查看报告');
    await tap('预演按负载降速');
    expect(find.textContaining('45.00 μm'), findsOneWidget);
    await tap('取消');
    expect(accepted, isNull);
    await tap('预演按负载降速');
    await tap('采用进给方案');
    expect((accepted as Json)['code'], 'REVISED');
    expect(tester.takeException(), isNull);
  });

  testWidgets('补切预演在编辑参数后失效，取消不改原工程，可以重新预演并确认', (tester) async {
    await tester.binding.setSurfaceSize(const Size(1100, 780));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final job = Job({
      'code': 'G0 Z10\nM30\n',
      'model': [48, 36, 16],
      'setup': {
        'height': 16,
        'pitch': .125,
        'tools': <Json>[],
        'drive': {'power_kw': 7.5, 'torque_nm': 18.0},
      },
    }, '球面凹模');
    final solid = <String, dynamic>{
      'available': true,
      'passed': false,
      'coverage_pct': 96.8,
      'residual_mm3': 810.16,
      'missing_mm3': 0.0,
      'blank_shortfall_mm3': 0.0,
      'deep': 0,
      'high': 64,
      'layers': 1,
      'stock_layers': 1,
      'step': [.125, .125],
    };
    final r = report()..['solid'] = solid;
    final calls = <Json>[];
    Object? accepted;
    Future<Json> engine(Json input) async {
      calls.add(input);
      if (input['angle'] == 19) throw Exception('刀柄与余料干涉');
      return {
        'tool': 2,
        'before': solid,
        'after': {...solid, 'residual_mm3': 10.16, 'high': 2},
        if (input['refine'] == true)
          'fine': {
            'pitch': .0625,
            'before': solid,
            'after': {...solid, 'residual_mm3': 12.315, 'high': 3},
          },
        'gain': 800.0,
        'cycles': 1,
        'strokes': 98,
        'omitted': 3,
        'blocked': 2,
        'reason': '刀杆与余料干涉',
        'segments': 1873,
        'seconds': 67.0,
        'start': 45.0,
        'code': 'NEW M30',
        'setup': job.setup,
      };
    }

    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Builder(
            builder: (context) => TextButton(
              onPressed: () async {
                accepted = await showDialog<Object>(
                  context: context,
                  builder: (_) => ReportDialog(job, r, readSection: engine),
                );
              },
              child: const Text('查看报告'),
            ),
          ),
        ),
      ),
    );
    Future<void> tap(String s) async {
      await tester.ensureVisible(find.text(s));
      await tester.pumpAndSettle();
      await tester.tap(find.text(s));
      await tester.pumpAndSettle();
    }

    await tap('查看报告');
    expect(find.text('余料补切'), findsOneWidget);
    await tap('余料补切');
    expect(calls, isEmpty);
    expect(find.text('追加到程序'), findsNothing);
    await tap('预演补切');
    expect(calls.single['op'], 'rest_plan');
    expect(calls.single['refine'], true);
    expect(find.textContaining('12.315'), findsOneWidget);
    expect(find.textContaining('800.000'), findsOneWidget);
    expect(find.textContaining('伸出 / 刀径 6.25'), findsOneWidget);
    expect(find.textContaining('刀杆与余料干涉'), findsOneWidget);
    await tap('同时校验加密网格');
    expect(find.text('追加到程序'), findsNothing);
    await tap('预演补切');
    expect(calls.last['refine'], false);
    expect(find.textContaining('12.315'), findsNothing);
    final angle = find.byKey(const ValueKey('rest-angle'));
    await tester.enterText(angle, '19');
    await tester.pumpAndSettle();
    expect(find.text('追加到程序'), findsNothing);
    await tap('预演补切');
    expect(find.textContaining('刀柄与余料干涉'), findsOneWidget);
    await tester.enterText(angle, '20');
    await tap('预演补切');
    expect(calls.last['angle'], 20);
    await tester.binding.setSurfaceSize(const Size(470, 400));
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    await tap('取消');
    expect(accepted, isNull);
    expect(job.info['code'], 'G0 Z10\nM30\n');
    await tester.binding.setSurfaceSize(const Size(1100, 780));
    await tester.pumpAndSettle();
    await tap('余料补切');
    await tap('预演补切');
    await tap('追加到程序');
    expect((accepted as Json)['code'], 'NEW M30');
  });
  testWidgets('full-depth map and residual point on narrow layout', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(720, 650));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final job = Job({
      'code': 'G0 Z5',
      'setup': {
        'pitch': .25,
        'drive': {'power_kw': 7.5, 'torque_nm': 18.0},
      },
    }, '双面导轨');
    final r = report()
      ..['normal'] = {
        'initial': 512,
        'local': 96,
        'measured': 604,
        'unresolved': 4,
        'side': 83,
        'range': 1.25,
        'high': 8,
        'deep': 0,
        'left': {
          'point': [1, 2, 3],
          'signed_mm': 0.067,
        },
      }
      ..['solid'] = {
        'access': {
          'top_mm3': 300,
          'bottom_mm3': 22,
          'open_mm3': 50,
          'enclosed_mm3': 7404,
          'hidden_at': [1, 2, 3],
        },
        'available': true,
        'passed': false,
        'coverage_pct': 82.40087,
        'residual_mm3': 7776,
        'missing_mm3': 0,
        'blank_shortfall_mm3': 0,
        'deep': 0,
        'high': 64,
        'layers': 1,
        'stock_layers': 1,
        'map': {'values': 'AQIECA==', 'width': 2, 'height': 2},
        'left_at': [0, -10, -18.5],
        'max_left': 3,
      };
    await tester.pumpWidget(
      MaterialApp(home: Scaffold(body: ReportDialog(job, r))),
    );
    expect(
      find.byWidgetPredicate((w) => w is CustomPaint && w.painter is SolidMap),
      findsOneWidget,
    );
    expect(find.text('7776.000 mm³'), findsOneWidget);
    expect(find.text('未通过'), findsOneWidget);
    expect(find.text('单列最大余量 ↗'), findsOneWidget);
    expect(find.text('轴向遮挡区 ↗'), findsOneWidget);
    expect(find.text('曲面法向抽检'), findsOneWidget);
    expect(find.text('0.0670 mm'), findsOneWidget);
    expect(find.text('X / Y 侧向复算'), findsOneWidget);
    r['lateral'] = {
      'passed': false,
      'ms': 1050.0,
      'sweeps': 7,
      'x': r['solid'],
      'y': r['solid'],
    };
    r['surface_band'] = {
      'rays': [7, 1],
      'inside': [3, 0],
      'outside': [4, 1],
      'unresolved': [0, 0],
    };
    r['solid']['step'] = [.25, .25];
    await tester.pumpWidget(
      MaterialApp(home: Scaffold(body: ReportDialog(job, r))),
    );
    expect(find.text('异常列三维复核'), findsOneWidget);
    expect(find.text('沿 X 轴 · YZ 截面'), findsOneWidget);
    expect(find.text('沿 Y 轴 · XZ 截面'), findsOneWidget);
    expect(
      find.byWidgetPredicate((w) => w is CustomPaint && w.painter is SolidMap),
      findsNWidgets(3),
    );
    expect(tester.takeException(), isNull);
  });
  testWidgets(
    'report presents both profile and load at narrow desktop widths',
    (tester) async {
      final job = Job({
        'code': 'G0 Z5',
        'setup': {
          'pitch': .10000000149,
          'drive': {'power_kw': 7.5, 'torque_nm': 18.0},
        },
      }, '试切');
      for (final size in [const Size(680, 480), const Size(1426, 840)]) {
        await tester.binding.setSurfaceSize(size);
        await tester.pumpWidget(
          MaterialApp(home: Scaffold(body: ReportDialog(job, report()))),
        );
        expect(find.text('0.1000 mm'), findsOneWidget);
        expect(find.text('12 / 12'), findsOneWidget);
        expect(find.text('加密复算'), findsOneWidget);
        expect(tester.takeException(), isNull);
      }
      await tester.binding.setSurfaceSize(null);
    },
  );
}
