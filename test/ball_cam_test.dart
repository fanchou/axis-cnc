import 'package:cnc/solid_import.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('导入时从孔径和背面台阶预填工序，参数允许修改', (tester) async {
    await tester.pumpWidget(
      const MaterialApp(
        home: Scaffold(
          body: SolidCamOptions(
            {
              'height': 12.0,
              'width': 54.0,
              'depth': 36.0,
              'round': false,
              'facets': 11232,
              'strategy': {
                'diameter': 6.0,
                'step': 2.0,
                'rear': 3.5,
                'pitch': 0.125,
                'finish': 4.0,
                'bores': 10,
                'bore_min': 4.2,
                'front_levels': [2.3],
                'back_levels': [3.5],
                'curved': false,
              },
            },
            '座体.step',
            [],
          ),
        ),
      ),
    );
    expect(find.textContaining('10 组圆孔'), findsOneWidget);
    expect(find.text('3.5'), findsOneWidget);
    expect(find.text('0.125'), findsOneWidget);
    expect(find.text('4.0'), findsOneWidget);
    await tester.enterText(find.byType(TextFormField).at(2), '2.8');
    expect(find.text('2.8'), findsOneWidget);
  });
  testWidgets(
    'optional ball pass keeps rest cutter independent and validates tilt',
    (tester) async {
      await tester.binding.setSurfaceSize(const Size(960, 900));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      (List<double>, String, bool)? result;
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Builder(
              builder: (context) => TextButton(
                onPressed: () async {
                  result = await showDialog<(List<double>, String, bool)>(
                    context: context,
                    builder: (_) => const SolidCamOptions(
                      {
                        'height': 16.0,
                        'width': 48.0,
                        'depth': 36.0,
                        'round': false,
                        'facets': 100,
                        'boss_count': 3,
                      },
                      '凹模.step',
                      [],
                    ),
                  );
                },
                child: const Text('导入'),
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.text('导入'));
      await tester.pumpAndSettle();
      expect(find.byType(TextFormField), findsNWidgets(5));
      expect(find.textContaining('3 处圆形凸台'), findsOneWidget);
      final boss = find.widgetWithText(SwitchListTile, '45° 凸台根部精修');
      expect(tester.widget<SwitchListTile>(boss).value, isTrue);
      await tester.tap(boss);
      await tester.pumpAndSettle();
      expect(tester.widget<SwitchListTile>(boss).value, isFalse);
      await tester.enterText(find.byType(TextFormField).at(4), '3');
      await tester.tap(find.text('球刀曲面精修'));
      await tester.pumpAndSettle();
      expect(find.byType(TextFormField), findsNWidgets(8));
      final polish = find.text('按几何自动精修');
      expect(polish, findsOneWidget);
      await tester.ensureVisible(polish);
      await tester.pumpAndSettle();
      await tester.tap(polish);
      await tester.pumpAndSettle();
      expect(find.textContaining('贯通等截面'), findsOneWidget);
      final guided = find.text('随形刀轴与残高控制');
      expect(guided, findsOneWidget);
      await tester.ensureVisible(guided);
      await tester.tap(guided);
      await tester.pumpAndSettle();
      expect(find.byType(TextFormField), findsNWidgets(11));
      await tester.tap(guided);
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextFormField).at(7), '45');
      await tester.tap(find.text('生成刀路并载入'));
      await tester.pumpAndSettle();
      expect(result, isNull);
      expect(find.textContaining('摆角上限为'), findsOneWidget);
      await tester.enterText(find.byType(TextFormField).at(7), '21');
      await tester.tap(find.text('生成刀路并载入'));
      await tester.pumpAndSettle();
      expect(result!.$1, [6.0, 2.0, 0.0, .25, 3.0, 4.0, .32, 21.0]);
      expect(result!.$3, isFalse);
    },
  );
}
