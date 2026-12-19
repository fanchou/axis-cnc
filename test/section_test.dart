import 'dart:async';
import 'package:cnc/engine.dart';
import 'package:cnc/section.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

final job = Job({'code': 'M30', 'cols': 8, 'rows': 6}, '双台阶');
final Json solid = {
  'step': [.25, .50],
  'left_at': [-.375, .75, -1.0],
  'over_at': [.875, -.25, -2.0],
  'access': {
    'hidden_at': [.125, -1.25, -2.0],
  },
};
Json slice(Json q) => {
  ...q,
  'columns': List.generate(
    q['plane'] == 'xz' ? 8 : 6,
    (_) => [
      [
        [-4.0, -3.0],
        [-1.0, 0.0],
      ],
      [
        [-0.2, 0.0],
      ],
      [
        [-2.0, -1.75],
      ],
    ],
  ),
  'origin': -1.0,
  'floor': -4.0,
  'extra_mm2': .4,
  'missing_mm2': .5,
  'pitch': q['plane'] == 'xz' ? .25 : .50,
};

void main() {
  testWidgets(
    'section jumps to hidden cavity, keeps XY through axis switches and resizing',
    (tester) async {
      final requests = <Json>[];
      await tester.pumpWidget(
        MaterialApp(
          home: SectionDialog(
            job: job,
            solid: solid,
            read: (q) async {
              requests.add(q);
              return slice(q);
            },
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(requests.single, {'op': 'section', 'plane': 'xz', 'index': 0});
      expect(find.text('实料  2 层'), findsOneWidget);
      expect(find.text('选中列余量 / 缺料  0.2000 / 0.2500 mm'), findsOneWidget);
      await tester.tap(find.text('YZ'));
      await tester.pumpAndSettle();
      expect(requests.last['index'], 4);
      expect(requests.last['plane'], 'yz');
      await tester.tap(find.text('最大余量'));
      await tester.pumpAndSettle();
      expect(requests.last['index'], 2);
      await tester.tap(find.byTooltip('下一层'));
      await tester.pumpAndSettle();
      expect(requests.last['index'], 3);
      for (final size in [const Size(380, 330), const Size(1650, 910)]) {
        await tester.binding.setSurfaceSize(size);
        await tester.pumpAndSettle();
        expect(tester.takeException(), isNull);
      }
      addTearDown(() => tester.binding.setSurfaceSize(null));
    },
  );
  testWidgets('drag coalesces pending requests and rejects obsolete replies', (
    tester,
  ) async {
    final requests = <Json>[];
    final first = Completer<Json>();
    await tester.pumpWidget(
      MaterialApp(
        home: SectionDialog(
          job: job,
          solid: solid,
          read: (q) async {
            requests.add(q);
            return requests.length == 1 ? first.future : slice(q);
          },
        ),
      ),
    );
    await tester.tap(find.text('最大余量'));
    await tester.pump();
    await tester.tap(find.text('最大缺料'));
    await tester.pump();
    expect(requests.length, 1);
    first.complete(slice(requests.first));
    await tester.pumpAndSettle();
    expect(requests.length, 2);
    expect(requests.last['index'], 2);
    expect(find.text('余料面积  0.400 mm²'), findsOneWidget);
  });
}
