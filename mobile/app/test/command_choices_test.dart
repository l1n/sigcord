// What a command's option can be, over the box: up to 25 choices of up to
// 100 letters, which took the whole screen and more (lib/commands.dart).

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/commands.dart' show CommandOptionsHint;

void main() {
  testWidgets('every choice can be got at over a keyboard', (tester) async {
    // A small phone's, less its keyboard.
    tester.view
      ..physicalSize = const Size(360, 380)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final picked = <String>[];
    await tester.pumpWidget(MaterialApp(
      home: Scaffold(
        body: Column(children: [
          const Expanded(child: SizedBox()),
          CommandOptionsHint(
            hint: {
              'name': 'weather',
              'choices': [for (var i = 1; i <= 25; i++) 'Observatory number $i, on the hill'],
            },
            onAdd: (_) {},
            onChoice: picked.add,
          ),
          const SizedBox(height: 56, child: Text('The box')),
        ]),
      ),
    ));
    expect(tester.takeException(), isNull, reason: 'it all has room');
    final last = find.text('Observatory number 25, on the hill');
    await tester.ensureVisible(last);
    await tester.pumpAndSettle();
    await tester.tap(last);
    expect(picked, ['Observatory number 25, on the hill']);
    expect(tester.getBottomLeft(find.text('The box')).dy, lessThanOrEqualTo(380));
  });
}
