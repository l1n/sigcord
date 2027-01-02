// Waits that don't stay silent (lib/slow_wait.dart).
import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/slow_wait.dart';

void main() {
  testWidgets('says what it waits for, then what to do', (t) async {
    var again = 0;
    await t.pumpWidget(MaterialApp(home: SlowWait('Opening the files…', log: 'the files', again: () => again++)));
    await t.pump(const Duration(seconds: 4));
    expect(find.textContaining('Opening'), findsNothing);
    await t.pump(const Duration(seconds: 2));
    expect(find.text('Opening the files…'), findsOneWidget);
    expect(find.text('Try again'), findsNothing);
    await t.pump(const Duration(seconds: 25));
    expect(find.textContaining('This is taking too long.'), findsOneWidget);
    await t.tap(find.text('Try again'));
    expect(again, 1);
  });

  testWidgets('a start that never comes is an error, and one that comes late is put away', (t) async {
    final start = Completer<String>();
    final late = <String>[];
    Object? error;
    orSay(start.future, 'It didn’t start.', late: late.add).then<void>((_) {}, onError: (Object e) => error = e);
    await t.pump(const Duration(seconds: 29));
    expect(error, null);
    await t.pump(const Duration(seconds: 2));
    expect('$error', 'It didn’t start.');
    start.complete('session');
    await t.pump();
    expect(late, ['session']);
    expect(await orSay(Future.value(1), ''), 1);
  });
}
