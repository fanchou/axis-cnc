import 'dart:ui' as ui;
import 'package:cnc/engine.dart';
import 'package:cnc/main.dart';
import 'package:cnc/panels.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

class _TestEngine implements Engine {
  _TestEngine(this.job, this.onFrame, this.onError);
  final Job job;
  final commands = <Json>[];
  Json? inspection, proposal;
  @override
  int? get mainTextureId => null;
  @override
  int? get detailTextureId => null;
  @override
  final void Function(Frame) onFrame;
  @override
  final void Function(String) onError;
  @override
  Future<Json> command(Json input) async {
    commands.add(input);
    if (input['op'] == 'verify' && inspection != null) return inspection!;
    if (input['op'] == 'rest_plan' && proposal != null) return proposal!;
    if (input['op'] == 'material') {
      return {
        'setup': {
          ...job.setup,
          for (final k in ['material', 'density', 'kc']) k: input[k],
        },
      };
    }
    if (input['op'] == 'load') {
      return {...job.info, 'setup': input['setup'], 'code': input['code']};
    }
    if (input['op'] == 'workpiece') {
      final p = (job.info['workpieces'] as List).singleWhere(
        (p) => p['key'] == input['key'],
      );
      return {
        ...job.info,
        'part': p,
        'design': true,
        'model': [144, 144, 39],
      };
    }
    return job.info;
  }

  Request? last;
  @override
  void draw(Request request) => last = request;
  @override
  void dispose() {}
}

// A detached overlay is still sent to the Windows accessibility bridge.
// The native tree rejects the whole update if the linked parent is missing.
void expectLinkedOverlays(WidgetTester tester) {
  final parents = <Object>{};
  final children = <Object, int>{};
  bool visit(SemanticsNode node) {
    if (node.traversalParentIdentifier case final Object key) {
      parents.add(key);
    }
    if (node.traversalChildIdentifier case final Object key) {
      children[key] = node.id;
    }
    node.visitChildren(visit);
    return true;
  }

  visit(
    tester.binding.renderViews.single.owner!.semanticsOwner!.rootSemanticsNode!,
  );
  expect(
    children.keys
        .where((key) => !parents.contains(key))
        .map((key) => children[key]),
    isEmpty,
    reason: 'Detached accessibility overlay IDs',
  );
}

void main() {
  final job = Job({
    'setup': {
      'tools': [
        {
          'id': 1,
          'ball': false,
          'diameter': 8,
          'flute': 24,
          'length': 38,
          'teeth': 3,
        },
      ],
      'width': 50,
      'depth': 40,
      'height': 18,
      'round': false,
      'pitch': .2,
      'density': 2.7,
      'drive': {'power_kw': 10, 'torque_nm': 20},
    },
    'cols': 250,
    'rows': 200,
    'catalog': [
      ...List.generate(22, (i) => ['test-$i', '测试件', '工艺', 'clear', '加工']),
      ['spiral-shaft', '跨肩螺旋轴', 'CAD · 连续五轴', 'clear', '轴肩'],
      ['barrel-cam', '双波鼓形凸轮', 'CAD · 连续五轴', 'clear', '双槽'],
      ['fluted-crown', '六瓣弧槽冠轮', 'CAD · 连续五轴', 'clear', '叶瓣'],
      ['twist-blisk', '十二叶整体涡轮盘', 'CAD · 连续五轴', 'clear', '双面'],
    ],
    'code': '(test)\r\nG0 Z5\r\nM3 S5000\r\nG1 Z-2 F300\r\nG0 Z5\r\nM30\r\n',
    'lines': [
      [2, 0],
      [4, 1.25],
      [5, 3.0],
    ],
    'segments': 3,
    'length': 34.0,
    'total': 3.8,
  }, '测试件');
  testWidgets('示例库统一展示四个完整工件，选择后从毛坯播放', (tester) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(1440, 860);
    addTearDown(tester.view.reset);
    late _TestEngine engine;
    final full = Job({
      ...job.info,
      'model': [104, 104, 54],
      'design': true,
    }, '成品');
    await tester.pumpWidget(
      MaterialApp(
        home: Simulator(
          createEngine: (f, e) => engine = _TestEngine(full, f, e),
        ),
      ),
    );
    await tester.pump();
    expect(find.byTooltip('五轴实切'), findsNothing);
    expect(engine.commands.last['id'], 25);
    Finder card(int i) => find.descendant(
      of: find.byType(Dialog),
      matching: find.text(job.info['catalog'][i][1]),
    );
    for (final id in [22, 23, 24, 25]) {
      {
        await tester.tap(find.byTooltip('整机'));
        await tester.pump();
        await tester.tap(find.byTooltip('示例库'));
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 400));
        for (final i in [22, 23, 24, 25]) {
          expect(card(i), findsOneWidget);
        }
        expect(find.text('五轴实切'), findsNothing);
        await tester.tap(card(id));
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 400));
        await tester.pump();
      }
      expect(engine.commands.last['id'], id);
      expect(engine.last!.$3, 0.0);
      expect(
        engine.last!.$7 & (1 | 2 | 4 | 32 | 64 | 128 | 256 | 512),
        4 | 512,
      );
      expect(find.byTooltip('暂停'), findsOneWidget);
      await tester.tap(find.byTooltip('查看成品'));
      await tester.pump();
      expect(engine.last!.$3, job.duration);
      expect(engine.last!.$7 & (1 << 19 | 4 | 32), 32);
      await tester.tap(find.byTooltip('回到起点'));
      await tester.pump();
      expect(engine.last!.$3, 0.0);
      expect(engine.last!.$7 & (1 << 19 | 4 | 32), 4);
      expect(tester.takeException(), isNull);
    }
  });
  testWidgets('五轴切削提示区分联动空走和实际去料', (tester) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(1440, 860);
    addTearDown(tester.view.reset);
    final part = Job({
      ...job.info,
      'timeline': {
        'runs': [
          [0.0, 3.0, 2, 4, 3, 1, 78.0, 360.0],
        ],
        'seconds': [3.0, 3.0, 3.0, 3.0],
      },
    }, '模拟联动');
    late _TestEngine engine;
    await tester.pumpWidget(
      MaterialApp(
        home: Simulator(
          createEngine: (f, e) => engine = _TestEngine(part, f, e),
        ),
      ),
    );
    await tester.pump();
    final req = engine.last!;
    for (final (rate, angular, active) in [
      (0.0, 10.0, false),
      (12.5, 0.0, false),
      (12.5, 10.0, true),
    ]) {
      final axes = List<double>.filled(58, 0)
        ..[3] = 61
        ..[4] = 270
        ..[11] = 4
        ..[13] = 9600
        ..[14] = 950
        ..[15] = 1
        ..[18] = rate
        ..[48] = 5
        ..[49] = -10
        ..[50] = 2
        ..[51] = angular
        ..[52] = 42;
      engine.onFrame((
        image: null,
        axes: axes,
        time: req.$3,
        alarm: null,
        request: req,
        serviceMs: 5,
      ));
      await tester.pump();
      expect(find.text('五轴切削'), active ? findsOneWidget : findsNothing);
      expect(find.textContaining('61.00°'), findsWidgets);
    }
  });
  testWidgets('打开菜单直接提供四件 CAD 的可回放工程', (tester) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(1440, 860);
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        home: Simulator(createEngine: (f, e) => _TestEngine(job, f, e)),
      ),
    );
    await tester.pump();
    await tester.tap(find.byTooltip('打开'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    for (final title in ['多级沉孔座', '双面交叉槽', '圆弧导向槽', '偏心球窝 · 五轴随形']) {
      expect(find.textContaining(title), findsOneWidget);
    }
  });
  testWidgets('从整窗播放栏选择五轴联动，跳转加工舱并保持机床固定视角', (tester) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(1440, 860);
    addTearDown(tester.view.reset);
    final part = Job({
      ...job.info,
      'code':
          'G90 G21\nG0 Z5\nM3 S5000\nG1 X2 Y4 Z-1 A7 C14 F300\nG0 Z5\nM30\n',
      'timeline': {
        'runs': [
          [1.25, 3.0, 4, 4, 3, 1, 7.0, 14.0],
        ],
        'seconds': [1.75, 1.75, 1.75, 1.75],
        'phases': [
          [0.0, 'finish', 2],
        ],
      },
    }, '五轴试切');
    late _TestEngine engine;
    await tester.pumpWidget(
      MaterialApp(
        home: Simulator(
          createEngine: (f, e) => engine = _TestEngine(part, f, e),
        ),
      ),
    );
    await tester.pump();
    for (final width in [900, 1112, 1440]) {
      tester.view.physicalSize = Size(width.toDouble(), 680);
      await tester.pump();
      expect(tester.takeException(), isNull);
      expect(find.byTooltip('A/C 轴观察'), findsOneWidget);
    }
    await tester.tap(find.byTooltip('A/C 轴观察'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    await tester.tap(find.text('观看五轴联动'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    expect(tester.takeException(), isNull);
    expect(engine.last!.$3, 1.25);
    expect(engine.last!.$7 & (4 | 256 | 1 | 64 | 128 | 32), 4 | 256);
    expect(find.byTooltip('暂停'), findsOneWidget);
  });
  testWidgets('凸台精修直达对应程序并停在工位，等待播放', (tester) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(1426, 853);
    addTearDown(tester.view.reset);
    final part = Job({
      ...job.info,
      'code': 'G21\nG0 Z5\n(BOSS WALL FINISH)\nG1 Z-2 F300\nG0 Z5\nM30\n',
    }, '摇臂');
    late _TestEngine engine;
    await tester.pumpWidget(
      MaterialApp(
        home: Simulator(
          createEngine: (f, e) => engine = _TestEngine(part, f, e),
        ),
      ),
    );
    await tester.pump();
    await tester.tap(find.byTooltip('凸台精修'));
    await tester.pump();
    expect(engine.last!.$3, 1.25);
    expect(engine.last!.$7 & ((1 << 19) | 128 | 32), 0);
    expect(find.byTooltip('播放'), findsOneWidget);
    expect(find.text('16.0×'), findsOneWidget);
  });
  testWidgets('静止自动细化四轮，移动和原始网格立即中断', (tester) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(1426, 853);
    addTearDown(tester.view.reset);
    late _TestEngine engine;
    await tester.pumpWidget(
      MaterialApp(
        home: Simulator(
          createEngine: (f, e) => engine = _TestEngine(job, f, e),
        ),
      ),
    );
    await tester.pump();
    await tester.tap(find.byTooltip('工位'));
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.space);
    await tester.pump();
    final normal = engine.last!;
    Future<void> deliver(Request req) async {
      final recorder = ui.PictureRecorder();
      ui.Canvas(recorder);
      final image = recorder.endRecording().toImageSync(req.$1, req.$2 + 216);
      final axes = List<double>.filled(48, 0)
        ..[10] = req.$3
        ..[12] = 0
        ..[31] = 5;
      engine.onFrame((
        image: image,
        axes: axes,
        time: req.$3,
        alarm: null,
        request: req,
        serviceMs: 5,
      ));
      await tester.pump();
    }

    await deliver(normal);
    await tester.pump(const Duration(milliseconds: 90));
    expect(engine.last!.$7 >> 23, 0);
    await tester.pump(const Duration(milliseconds: 150));
    for (int step = 1; step <= 4; step++) {
      final req = engine.last!;
      expect(req.$7 >> 23, step);
      expect(req.$3, normal.$3);
      await deliver(req);
      await tester.pump(const Duration(milliseconds: 35));
    }
    expect(find.textContaining('超采样完成'), findsOneWidget);
    await tester.pump(const Duration(seconds: 1));
    expect(engine.last!.$7 >> 23, 4);
    await tester.dragFrom(const Offset(640, 372), const Offset(40, 35));
    await tester.pump();
    expect(engine.last!.$7 >> 23, 0);
    await deliver(engine.last!);
    await tester.pump(const Duration(milliseconds: 240));
    final stale = engine.last!;
    expect(stale.$7 >> 23, 1);
    await tester.tap(find.byTooltip('原始网格'));
    await tester.pump();
    await deliver(stale);
    await tester.pump(const Duration(milliseconds: 300));
    expect(engine.last!.$7 >> 23, 0);
    expect(engine.last!.$7 & (1 << 22), isNonZero);
    await tester.tap(find.byTooltip('原始网格'));
    await tester.pump();
    await tester.tap(find.byTooltip('画质设置'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 350));
    await tester.tap(find.text('流畅优先'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 350));
    await deliver(engine.last!);
    await tester.pump(const Duration(milliseconds: 300));
    expect(engine.last!.$7 >> 23, 0);
    await tester.pumpWidget(const SizedBox());
  });
  testWidgets('超宽屏保留工件边缘分辨率并区分两种 STL', (tester) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(3440, 1392);
    addTearDown(tester.view.reset);
    late _TestEngine engine;
    await tester.pumpWidget(
      MaterialApp(
        home: Simulator(
          createEngine: (f, e) => engine = _TestEngine(job, f, e),
        ),
      ),
    );
    await tester.pump();
    final frame = engine.last!;
    expect(frame.$1, greaterThanOrEqualTo(2688));
    expect(frame.$1 % 64, 0);
    expect(frame.$1 * frame.$2, lessThanOrEqualTo(3360000));
    await tester.tap(find.byTooltip('保存'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    expect(find.text('导出原始网格 STL…'), findsOneWidget);
    expect(find.text('导出重建轮廓 STL…'), findsOneWidget);
    await tester.tapAt(const Offset(20, 20));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    tester.view.physicalSize = const Size(5120, 2160);
    await tester.pump();
    await tester.pump();
    expect(engine.last!.$1 * engine.last!.$2, lessThanOrEqualTo(3360000));
  });
  for (final direct in [false, true]) {
    testWidgets('确认补切保留目标、恢复空格键与撤销，入口为${direct ? "自动预演" : "报告"}', (
      tester,
    ) async {
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const Size(1440, 860);
      addTearDown(tester.view.reset);
      late _TestEngine engine;
      final source = Job({
        ...job.info,
        'model': [50, 40, 18],
        'workpieces': [
          {
            'key': 'rocker',
            'title': '摇臂',
            'complete': false,
            'operation': '试验',
          },
        ],
      }, '补切件');
      final solid = {
        'available': true,
        'passed': false,
        'high': 100,
        'deep': 0,
        'coverage_pct': 95.1,
        'layers': 1,
        'stock_layers': 1,
        'residual_mm3': 15.0,
        'missing_mm3': 0.0,
        'blank_shortfall_mm3': 0.0,
      };
      final inspection = <String, dynamic>{
        'ms': 20,
        'solid': solid,
        'time': 3.8,
        'removed': 10.0,
        'support': {'bodies': 1, 'jaws': 2, 'loose': 0, 'jaw_contacts': 2},
        'profile': {
          'within': 12,
          'points': 12,
          'deep': 0,
          'high': 0,
          'rms': .005,
          'limits': {'over_mm': .02, 'left_mm': .05},
        },
        'process': {
          'cut': 1.0,
          'rapid': 2.0,
          'air': 0.0,
          'tools': [],
          'line': 0,
          'ratio': .2,
          'peak_kw': .4,
          'peak_nm': .8,
          'curve': [.1, .2, .1, 0.0],
        },
      };
      final proposal = <String, dynamic>{
        'code': 'G0 Z10\nT2 M6\nM30',
        'setup': {
          ...job.setup,
          'tools': [
            job.tool(0),
            {...job.tool(0), 'id': 2, 'ball': true},
          ],
        },
        'before': solid,
        'after': {...solid, 'residual_mm3': 5.0},
        'start': 2.6,
        'seconds': 1.2,
        'gain': 10.0,
        'tool': 2,
        'strokes': 2,
        'cycles': 1,
        'segments': 18,
      };
      await tester.pumpWidget(
        MaterialApp(
          home: Simulator(
            restKey: direct ? 'rocker' : null,
            createEngine: (f, e) => engine = _TestEngine(source, f, e)
              ..inspection = inspection
              ..proposal = proposal,
          ),
        ),
      );
      Future<void> tap(Finder button) async {
        await tester.tap(button);
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 400));
        await tester.pump();
      }

      await tester.pump();
      if (direct) {
        await tester.pump(const Duration(milliseconds: 400));
        await tester.pump();
      } else {
        // The report may open after a child field released keyboard focus.
        FocusManager.instance.primaryFocus?.unfocus();
        await tester.pump();
        await tap(find.byTooltip('报告'));
        await tap(find.text('余料补切'));
        await tap(find.text('预演补切'));
      }
      await tap(find.text('追加到程序'));
      expect(engine.commands.last['op'], 'load');
      expect(engine.commands.last['retain'], true);
      expect(engine.commands.last['keep_target'], true);
      expect(engine.commands.last['code'], engine.proposal!['code']);
      expect(engine.last!.$3, 2.6);
      await tester.sendKeyEvent(LogicalKeyboardKey.space);
      await tester.pump();
      expect(find.byTooltip('暂停'), findsOneWidget);
      await tester.sendKeyEvent(LogicalKeyboardKey.space);
      await tester.pump();
      expect(find.byTooltip('播放'), findsOneWidget);
      // A material-only update keeps the already cut workpiece and its NC.
      (engine.commands.last['setup'] as Json)['density'] = 8.5;
      await tap(find.byTooltip('报告'));
      await tap(find.text('撤销补切'));
      expect(engine.commands.last['code'], source.info['code']);
      expect(engine.commands.last['setup'], {...source.setup, 'density': 8.5});
      expect(tester.takeException(), isNull);
    });
  }
  testWidgets('换刀列表可以定位，空主轴不冒用新刀，窄窗口不溢出', (tester) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(1440, 860);
    addTearDown(tester.view.reset);
    final source = Job({
      ...job.info,
      'setup': {
        ...job.setup,
        'tools': [
          job.tool(0),
          {...job.tool(0), 'id': 42, 'ball': true},
        ],
      },
      'total': 200.0,
      'changes': [
        {
          'line': 3,
          'start': 50.0,
          'end': 60.0,
          'old': 0,
          'new': 1,
          'from': 0,
          'to': 1,
          'edges': [51, 52, 53, 54, 55, 56, 57, 58, 59],
        },
      ],
    }, '换刀试件');
    late _TestEngine engine;
    await tester.pumpWidget(
      MaterialApp(
        home: Simulator(
          createEngine: (f, e) => engine = _TestEngine(source, f, e),
        ),
      ),
    );
    await tester.pump();
    await tester.tap(find.byTooltip('换刀回放'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    expect(find.text('换刀时自动降至 1×'), findsOneWidget);
    await tester.tap(find.text('T1 → T42'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    expect(engine.last!.$3, 50);
    final recorder = ui.PictureRecorder();
    ui.Canvas(recorder);
    final image = recorder.endRecording().toImageSync(832, 728);
    final d = List<double>.filled(48, 0)
      ..[10] = 55.25
      ..[11] = 3
      ..[12] = -1
      ..[15] = 6;
    engine.onFrame((
      image: image,
      axes: d,
      time: 55.25,
      alarm: null,
      request: engine.last!,
      serviceMs: 5,
    ));
    await tester.pump();
    expect(find.textContaining('刀盘转位'), findsWidgets);
    expect(find.textContaining('空主轴'), findsWidgets);
    expect(find.textContaining('主轴安装面坐标   /   G54'), findsOneWidget);
    expect(find.textContaining('刀尖坐标'), findsNothing);
    for (final w in [1024.0, 760.0]) {
      tester.view.physicalSize = Size(w, 650);
      await tester.pump();
      expect(tester.takeException(), isNull);
    }
    await tester.pumpWidget(const SizedBox());
  });
  test('line jumps track executable blocks including modal-only lines', () {
    expect(job.source.length, 6);
    expect(job.lineTime(1, 0), 0);
    expect(job.lineTime(3, 0), 1.25);
    expect(job.lineTime(4, -1), 0);
    expect(job.lineTime(4, 1), 3.0);
    expect(job.lineTime(5, 1), 3.0);
    expect(job.duration, 3.8);
  });
  test('cutter names support legacy and custom geometry', () {
    expect(cutterLabel({'ball': true}), '球头铣刀');
    expect(cutterLabel({'profile': 'drill', 'angle': 118}), '麻花钻  118°');
    expect(cutterLabel({'profile': 'bull', 'corner': 1}), '圆鼻铣刀  R1');
    expect(cutterLabel({'profile': 'v', 'angle': 60}), 'V 形刀  60°');
  });
  test('hundredth-second clock carries into the next minute', () {
    expect(clockText(59.999), '01:00.00');
    expect(clockText(3661.25), '61:01.25');
  });
  testWidgets(
    'browse the seven CAD parts, inspect both faces, then cut the stock',
    (tester) async {
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const Size(1440, 860);
      addTearDown(tester.view.reset);
      late _TestEngine engine;
      final parts = [
        for (final key in [
          'rose',
          'impeller',
          'gear',
          'yoke',
          'plate',
          'barrel',
          'rocker',
        ])
          <String, dynamic>{
            'key': key,
            'title': '模型 $key',
            'complete': key == 'plate' || key == 'rose',
            'dimensions': '142 × 96 × 79',
            'features': 'CAD 结构',
            'operation': '试切程序',
          },
      ];
      final source = Job({
        ...job.info,
        'workpieces': parts,
        'catalog': List.generate(
          26,
          (i) => ['case$i', '加工示例 $i', '工艺', 'clear', '试切'],
        ),
      }, '起始程序');
      await tester.pumpWidget(
        MaterialApp(
          home: Simulator(
            createEngine: (f, e) => engine = _TestEngine(source, f, e),
          ),
        ),
      );
      await tester.pump();
      Future<void> tap(Finder finder) async {
        await tester.tap(finder);
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 400));
        await tester.pump();
      }

      for (final p in parts) {
        if (p == parts.first) {
          await tap(find.byTooltip('示例库'));
          await tap(find.text('复杂零件'));
        } else {
          await tap(find.byTooltip('零件库'));
        }
        expect(find.text('优化工序'), findsOneWidget);
        if (p == parts.last) await tap(find.byType(Switch).first);
        expect(find.text('整料双面铣削'), findsWidgets);
        expect(find.text('四刀联用'), findsOneWidget);
        await tester.scrollUntilVisible(
          find.text(p['title']),
          180,
          scrollable: find.descendant(
            of: find.byType(GridView),
            matching: find.byType(Scrollable),
          ),
        );
        await tester.pump(const Duration(milliseconds: 200));
        await tap(find.text(p['title']));
        expect(
          engine.commands.lastWhere((q) => q['op'] == 'workpiece')['optimized'],
          p != parts.last,
        );
        expect(find.byTooltip('一键综合验收'), findsOneWidget);
        expect(engine.last!.$7 & (1 << 19), isNonZero);
        await tap(find.byTooltip('底视'));
        expect(engine.last!.$5, lessThan(-1.56));
        await tap(find.text('播放去料'));
        expect(engine.last!.$7 & (1 << 19), 0);
        expect(engine.last!.$7 & 4, 4);
        expect(engine.last!.$7 & (1 << 22), 0);
        await tap(find.byTooltip('原始网格'));
        expect(engine.last!.$7 & (1 << 22), isNonZero);
        await tap(find.byTooltip('原始网格'));
        expect(engine.last!.$7 & (1 << 22), 0);
        await tap(find.byTooltip('CAD 目标'));
        expect(engine.last!.$7 & (1 << 19), isNonZero);
      }
      for (final width in [
        640,
        661,
        768,
        810,
        826,
        865,
        880,
        910,
        960,
        1000,
        1050,
        1070,
        1130,
        1150,
        1190,
        1280,
        1341,
        1536,
        1920,
      ]) {
        tester.view.physicalSize = Size(width.toDouble(), 810);
        await tester.pump();
        expectLinkedOverlays(tester);
        expect(tester.takeException(), isNull, reason: '窗口宽度 $width');
      }
    },
  );
  testWidgets(
    'material changes do not reload or reset, fixture inspection and remount are separate',
    (tester) async {
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const Size(1400, 860);
      addTearDown(tester.view.reset);
      final source = Job({
        ...job.info,
        'model': [50, 40, 18],
        'setup': {
          ...job.setup,
          'jaw': 4.0,
          'material': 'aluminum',
          'kc': 750.0,
        },
        'materials': [
          {
            'id': 'aluminum',
            'name': '铝合金',
            'swatch': 0xc4ced7,
            'kc': 750.0,
            'density': 2.7,
          },
          {
            'id': 'copper',
            'name': '紫铜',
            'swatch': 0xd58055,
            'kc': 700.0,
            'density': 8.93,
          },
        ],
      }, '带模型的程序');
      late _TestEngine engine;
      await tester.pumpWidget(
        MaterialApp(
          home: Simulator(
            createEngine: (f, e) => engine = _TestEngine(source, f, e),
          ),
        ),
      );
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 300));
      Future<void> click(Finder f) async {
        await tester.tap(f);
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 350));
        await tester.pump();
      }

      await click(find.byTooltip('暂停'));
      await click(find.byTooltip('下一程序行'));
      final held = engine.last!.$3;
      expect(held, greaterThan(0));
      await click(find.byTooltip('材质与装夹'));
      await click(find.text('紫铜'));
      await click(find.text('应用材质'));
      expect(engine.commands.last['op'], 'material');
      expect(engine.commands.last['material'], 'copper');
      expect(source.setup['density'], 8.93);
      expect(engine.last!.$3, held);
      await click(find.byTooltip('材质与装夹'));
      await click(find.text('查看夹具'));
      expect(engine.last!.$7 & (1 << 20), isNonZero);
      expect(engine.commands.last['op'], 'seating');
      expect(engine.commands.last['time'], held);
      await click(find.byTooltip('底面接触'));
      expect(engine.last!.$7 & (1 << 21), isNonZero);
      expect(engine.last!.$3, held);
      await click(find.byTooltip('工位'));
      expect(engine.last!.$7 & (1 << 20), 0);
      expect(engine.last!.$7 & (1 << 21), 0);
      await click(find.byTooltip('材质与装夹'));
      await click(find.text('对夹与平行垫铁'));
      await click(find.text('重新装夹并回到起点'));
      final op = engine.commands.last;
      expect(op['op'], 'load');
      expect(op['keep_target'], isTrue);
      expect(op['retain'], isTrue);
      expect(op['code'], source.info['code']);
      expect(op['setup']['parallels'], isTrue);
      expect(op['setup']['material'], 'copper');
      expect(engine.last!.$3, 0);
      expectLinkedOverlays(tester);
    },
  );
  testWidgets('simulator keeps accessibility overlays attached across resize', (
    tester,
  ) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(1424, 821);
    addTearDown(tester.view.reset);
    late _TestEngine engine;
    await tester.pumpWidget(
      MaterialApp(
        home: Simulator(
          createEngine: (frame, error) =>
              engine = _TestEngine(job, frame, error),
        ),
      ),
    );
    await tester.pump();
    expect(find.byType(Slider), findsOneWidget);
    await tester.tap(find.byTooltip('整机'));
    await tester.pump();
    expect(engine.last!.$7 & 384, 128);
    expect(engine.last!.$7 & 16, 0);
    await tester.tap(find.byTooltip('开门检查'));
    for (var i = 0; i < 14; i++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
    expect(engine.last!.$7 >> 10 & 255, 255);
    expect(engine.last!.$7 & (1 << 18), isNonZero);
    expect(find.byTooltip('播放'), findsOneWidget);
    final held = engine.last!.$3;
    await tester.tap(find.byTooltip('播放'));
    await tester.pump(const Duration(milliseconds: 100));
    expect(engine.last!.$7 >> 10 & 255, inInclusiveRange(1, 254));
    expect(engine.last!.$3, held);
    for (var i = 0; i < 12; i++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
    expect(engine.last!.$7 >> 10, 0);
    await tester.tap(find.byTooltip('开门检查'));
    await tester.pump(const Duration(milliseconds: 100));
    await tester.tap(find.byTooltip('加工舱'));
    await tester.pump();
    expect(engine.last!.$7 >> 10, 0);
    expect(engine.last!.$7 & 16, 16);
    for (final camera in {'整机': 128, '工位': 0, '加工舱': 256}.entries) {
      await tester.tap(find.byTooltip(camera.key));
      await tester.pump();
      expect(engine.last!.$7 & 384, camera.value);
      expectLinkedOverlays(tester);
    }
    for (final size in const [
      Size(1424, 821),
      Size(3440, 1390),
      Size(900, 720),
      Size(1424, 821),
    ]) {
      tester.view.physicalSize = size;
      await tester.pump();
      expectLinkedOverlays(tester);
    }
    expect(find.bySemanticsLabel('加工进度'), findsOneWidget);
    final tooltip = tester.state<RawTooltipState>(find.byTooltip('加工设置'));
    expect(tooltip.ensureTooltipVisible(), isTrue);
    await tester.pump(const Duration(milliseconds: 250));
    expectLinkedOverlays(tester);
    tester.view.physicalSize = const Size(3440, 1390);
    await tester.pump();
    expectLinkedOverlays(tester);
    Tooltip.dismissAllToolTips();
    await tester.pump(const Duration(seconds: 1));
    expectLinkedOverlays(tester);
    await tester.drag(find.byType(Slider), const Offset(240, 0));
    await tester.pump();
    expect(find.text('已暂停'), findsOneWidget);
    await tester.tap(find.byTooltip('播放倍速'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 350));
    expect(find.text('4.0×'), findsOneWidget);
    tester.view.physicalSize = const Size(1424, 821);
    await tester.pump();
    expectLinkedOverlays(tester);
    await tester.tap(find.text('4.0×'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 350));
    expectLinkedOverlays(tester);
    expect(find.text('4.0×'), findsOneWidget);
  });
  testWidgets('program panel seeks to the selected cut and opens editor', (
    tester,
  ) async {
    double? time;
    bool editing = false;
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SizedBox(
            width: 330,
            child: ProgramPanel(
              job,
              List.filled(32, 0.0)..[11] = 2,
              (v) => time = v,
              () => editing = true,
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('G1 Z-2 F300'));
    expect(time, 1.25);
    await tester.tap(find.text('编辑'));
    expect(editing, isTrue);
  });
}
