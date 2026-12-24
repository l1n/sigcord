// The start screen's half of encrypted files (lib/at_rest.dart): it waits
// for core, shows what core says, and asks before starting over.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/at_rest.dart';

Map<String, dynamic> screen({bool passes = false}) => {
      'screen': {
        'title': 'Can’t open your messages',
        'text': 'Their key is gone.',
        'over_ask': 'sigcord starts empty.',
        'passes': passes,
        'buttons': [
          {'do': 'retry', 'label': 'Try Again'},
          {'do': 'start_over', 'label': 'Link Again'},
        ],
      },
    };

void main() {
  test('waits for the files, showing each step', () async {
    final changes = StreamController<Map<String, dynamic>>.broadcast(sync: true);
    final steps = <Map<String, dynamic>?>[
      {'busy': '10%'},
      {'busy': '90%'},
      null,
    ];
    final shown = <Object?>[];
    var i = 0;
    await filesOpen(
      call: (m, [args = const {}]) async => {'opening': steps[i]},
      changes: changes.stream,
      show: (o) {
        shown.add(o?['busy']);
        if (o == null) return;
        i++;
        scheduleMicrotask(() => changes.add({'type': 'opening'}));
      },
    );
    expect(shown, ['10%', '90%', null]);
    expect(changes.hasListener, false);
  });

  test('a phone not yet unlocked is tried again by itself; a lost key isn’t', () async {
    for (final passes in [true, false]) {
      final changes = StreamController<Map<String, dynamic>>.broadcast();
      Map<String, dynamic>? opening = screen(passes: passes);
      final asked = <String>[];
      final done = filesOpen(
        call: (m, [args = const {}]) async {
          if (m == 'at_rest_do') {
            asked.add(args['do'] as String);
            opening = null;
            changes.add({'type': 'opening'});
          }
          return {'opening': opening};
        },
        changes: changes.stream,
        show: (_) {},
        retry: Duration.zero,
      );
      if (!passes) {
        await pumpEventQueue();
        expect(asked, isEmpty);
        opening = null;
        changes.add({'type': 'opening'});
      }
      await done;
      expect(asked, passes ? ['retry'] : isEmpty);
    }
  });

  testWidgets('core’s words and buttons; starting over is asked first', (t) async {
    final pressed = <String>[];
    await t.pumpWidget(MaterialApp(home: Scaffold(body: OpeningCard(opening: screen(), onDo: pressed.add))));
    expect(find.text('Their key is gone.'), findsOneWidget);
    await t.tap(find.text('Link Again'));
    await t.pumpAndSettle();
    expect(find.text('sigcord starts empty.'), findsOneWidget);
    await t.tap(find.text('Cancel'));
    await t.pumpAndSettle();
    expect(pressed, isEmpty);
    await t.tap(find.text('Link Again'));
    await t.pumpAndSettle();
    await t.tap(find.widgetWithText(FilledButton, 'Link Again'));
    await t.pumpAndSettle();
    expect(pressed, ['start_over']);
    await t.tap(find.text('Try Again'));
    expect(pressed, ['start_over', 'retry']);
    await t.pumpWidget(MaterialApp(home: Scaffold(body: OpeningCard(opening: const {'busy': '62%'}, onDo: pressed.add))));
    expect(find.text('62%'), findsOneWidget);
  });
}
