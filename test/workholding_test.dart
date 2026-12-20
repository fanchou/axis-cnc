import 'package:cnc/engine.dart';
import 'package:cnc/workholding.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  Job sample({bool flip = false}) => Job({
    'code': 'M30',
    'flip': flip ? 12.0 : null,
    'setup': {
      'round': true,
      'height': 26.0,
      'depth': 124.0,
      'jaw': flip ? 0.0 : 7.0,
      'bonded': flip,
      'parallels': false,
      'material': 'aluminum',
      'density': 2.70,
      'kc': 750,
    },
    'materials': [
      for (final (i, name) in [
        '铝合金',
        '中碳钢',
        '奥氏体不锈钢',
        '黄铜',
        '紫铜',
        '灰铸铁',
        '钛合金',
      ].indexed)
        <String, dynamic>{
          'id': i == 0 ? 'aluminum' : 'a$i',
          'name': name,
          'density': 2.70 + i,
          'kc': 750 + i,
          'swatch': 0x889999,
        },
    ],
  }, '测试工件');
  test('增高座只计入全摆角粘接装夹', () {
    final j = sample(flip: true);
    j.setup['drive'] = {'full_tilt': true, 'riser_26': true};
    expect(j.fixtureName, contains('增高'));
    expect(j.fixtureDescription, contains('36 mm'));
    j.setup['drive']['full_tilt'] = false;
    expect(j.fixtureName, '粘接底板');
    j.setup['bonded'] = false;
    expect(j.fixtureName, '未夹持');
  });

  testWidgets(
    'flip jobs use a bonded mount and custom inputs reject invalid values',
    (tester) async {
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const Size(1120, 800);
      addTearDown(tester.view.reset);
      final j = sample(flip: true);
      await tester.pumpWidget(
        MaterialApp(home: Scaffold(body: WorkholdingDialog(j, 100000, 20000))),
      );
      expect(find.text('四爪夹持'), findsNothing);
      expect(find.text('粘接底板'), findsOneWidget);
      expect(find.textContaining('216.00 g'), findsOneWidget);
      await tester.tap(find.text('自定义'));
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextFormField).first, '0');
      await tester.pumpAndSettle();
      expect(find.textContaining('密度范围'), findsOneWidget);
      expect(
        tester
            .widget<FilledButton>(find.widgetWithText(FilledButton, '应用材质'))
            .onPressed,
        isNull,
      );
      await tester.enterText(find.byType(TextFormField).first, '8.16');
      await tester.pumpAndSettle();
      expect(find.textContaining('652.80 g'), findsOneWidget);
      expect(
        tester
            .widget<FilledButton>(find.widgetWithText(FilledButton, '应用材质'))
            .onPressed,
        isNotNull,
      );
      expect(j.setup['density'], 2.7);
    },
  );
  testWidgets(
    'round blank offers four jaws, validates jaw height and resizes without overflow',
    (tester) async {
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const Size(1180, 850);
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(body: WorkholdingDialog(sample(), 1400, 175)),
        ),
      );
      expect(find.text('对夹与平行垫铁'), findsNothing);
      expect(find.text('四爪夹持'), findsOneWidget);
      await tester.enterText(find.byType(TextFormField), '27');
      await tester.pumpAndSettle();
      expect(find.textContaining('夹爪高度应'), findsOneWidget);
      for (final size in [
        const Size(640, 480),
        const Size(800, 600),
        const Size(1920, 1080),
      ]) {
        tester.view.physicalSize = size;
        await tester.pump();
        expect(tester.takeException(), isNull);
      }
    },
  );
}
