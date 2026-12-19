import 'dart:convert';
import 'dart:io';
import 'package:cnc/diagnostics.dart';
import 'package:cnc/engine.dart';
import 'package:cnc/rest.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

/// Optional release smoke. These are real FFI results, not golden screenshots.
void main() {
  const run = String.fromEnvironment('AXIS_REPORT', defaultValue: 'axis515');
  for (final name in [
    'rocker',
    'plate',
    'seat',
    'step',
    'rose',
    'gear',
    'yoke',
    'barrel',
    'impeller',
    'saddle',
    if (run == 'axis519' ||
        run == 'axis520' ||
        run == 'axis521' ||
        run == 'axis522')
      'bowl',
  ]) {
    testWidgets('实际综合报告 · $name', (tester) async {
      final record =
          jsonDecode(File('reports/$run/$name.json').readAsStringSync())
              as Json;
      final result = record['report'] as Json;
      final job = Job({
        'code': 'M30\n',
        'setup': record['setup'],
        'model': [1, 1, 1],
        if (name == 'impeller' && run == 'axis522')
          'timeline': {
            'runs': [
              jsonDecode(
                File('reports/$run/engagement.json').readAsStringSync(),
              )['run'],
            ],
          },
        if (name == 'bowl')
          'timeline': {
            'runs': [
              jsonDecode(
                File('reports/$run/bowl-radial.json').readAsStringSync(),
              )['run'],
            ],
          },
        'custom': name == 'plate',
      }, record['source']['title']);
      addTearDown(() => tester.binding.setSurfaceSize(null));
      for (final size in [const Size(1430, 860), const Size(570, 485)]) {
        await tester.binding.setSurfaceSize(size);
        await tester.pumpWidget(
          MaterialApp(
            home: Scaffold(
              body: ReportDialog(job, result, readSection: (_) async => {}),
            ),
          ),
        );
        await tester.pumpAndSettle();
        expect(find.text('局部加密   /   刀具扫掠重放'), findsOneWidget);
        if (run == 'axis520' || run == 'axis521' || run == 'axis522') {
          expect(find.text('异常列三维复核'), findsOneWidget);
          for (final axis in ['Z', 'X', 'Y']) {
            expect(find.text('$axis · 超出公差带'), findsOneWidget);
          }
        }
        if (run == 'axis522' && name == 'impeller') {
          expect(find.text('轮毂与叶面   /   自动选刀'), findsOneWidget);
          expect(find.text('连续五轴扫掠'), findsOneWidget);
          expect(find.textContaining('选中 T8'), findsNWidgets(4));
          expect(find.text('回放补切联动段'), findsOneWidget);
        }
        if ((result['bores']['features'] as List).isNotEmpty) {
          final tile = find.text('孔径与圆度估算');
          expect(tile, findsOneWidget);
          if (size.width < 600) {
            await tester.ensureVisible(tile);
            await tester.pumpAndSettle();
            await tester.tap(tile);
            await tester.pumpAndSettle();
            expect(find.text('径向峰谷差'), findsWidgets);
          }
        }
        if (name == 'bowl') {
          expect(find.text('回放最大去料所在的联动段'), findsOneWidget);
        }
        expect(verdict(result) == '综合抽检达标', result['qualified']);
        expect(
          find.textContaining('静挠度估值大于余量限值'),
          flexWarning(result) ? findsOneWidget : findsNothing,
        );
        expect(tester.takeException(), isNull);
      }
    });
  }
  testWidgets('多方向预演 · 逐组显示去除量和缺料检查结果', (tester) async {
    final r =
        jsonDecode(
              File(
                'reports/$run/${run != 'axis515' ? 'impeller' : 'yoke'}.json',
              ).readAsStringSync(),
            )
            as Json;
    final p = run != 'axis515'
        ? jsonDecode(
            File('reports/axis516/impeller-second.json').readAsStringSync(),
          )
        : r['source']['proposal'];
    final v = r['report'];
    final job = Job({
      'code': 'M30\n',
      'setup': r['setup'],
      'part': {'key': 'yoke'},
    }, '双耳回转支座');
    await tester.binding.setSurfaceSize(const Size(1024, 768));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: RestDialog(
            job: job,
            solid: v['solid'],
            read: (_) async => {
              'stages': p['stages'],
              'trials': p['trials'],
              'after': v['solid'],
              'checks': v,
              'tool': run != 'axis515' ? 4 : 8,
              'gain': p['stages'][0]['before'] - v['solid']['residual_mm3'],
              'seconds': 10,
              'cycles': 1,
              'strokes': 1,
              'segments': r['segments'],
            },
          ),
        ),
      ),
    );
    await tester.tap(find.text('多方向自动补切'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('预演补切'));
    await tester.pumpAndSettle();
    expect(find.textContaining('采用 6 / 6'), findsOneWidget);
    expect(find.text('追加到程序'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });
}
