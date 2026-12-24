// The link screen (lib/link_screen.dart): a code until the phone says yes,
// then that it's being set up; going back stops only a code.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:qr_flutter/qr_flutter.dart';
import 'package:signal_guilds/link_screen.dart';

void main() {
  late StreamController<Map<String, dynamic>> changes;
  late List<String> calls;
  late bool tooLate;
  bool? result;

  Future<void> open(WidgetTester t) async {
    changes = StreamController.broadcast(sync: true);
    calls = [];
    tooLate = false;
    result = null;
    await t.pumpWidget(MaterialApp(
      home: Builder(
        builder: (c) => TextButton(
          onPressed: () async => result = await Navigator.of(c).push<bool>(MaterialPageRoute(
            builder: (_) => LinkScreen(
              call: (m, [args = const {}]) async {
                calls.add(m);
                return m == 'link_cancel' ? {'linked': tooLate} : null;
              },
              changes: changes.stream,
            ),
          )),
          child: const Text('go'),
        ),
      ),
    ));
    await t.tap(find.text('go'));
    await t.pump();
    await t.pump(const Duration(seconds: 1));
    changes.add({'type': 'link_url', 'url': 'sgnl://made-up', 'text': 'Scan this'});
    await t.pump();
    expect(find.byType(QrImageView), findsOneWidget);
    expect(find.text('Scan this'), findsOneWidget);
  }

  Future<void> back(WidgetTester t) async {
    await t.binding.handlePopRoute();
    await t.pump();
    await t.pump(const Duration(seconds: 1));
  }

  testWidgets('once the phone says yes, no code: setting up, and back stays', (t) async {
    await open(t);
    changes.add({'type': 'link_registered', 'text': 'Linked. Setting up…'});
    await t.pump();
    expect(find.byType(QrImageView), findsNothing);
    expect(find.text('Linked. Setting up…'), findsOneWidget);
    await back(t);
    expect(find.text('Linked. Setting up…'), findsOneWidget);
    expect(calls, ['link']);
    changes.add({'type': 'linked'});
    await t.pump();
    await t.pump(const Duration(seconds: 1));
    expect(result, true);
  });

  testWidgets('going back stops a code, asking before the session goes', (t) async {
    await open(t);
    await back(t);
    expect(calls, ['link', 'link_cancel']);
    expect(result, false);
  });

  testWidgets('going back just as the phone says yes keeps the link', (t) async {
    await open(t);
    tooLate = true;
    await back(t);
    expect(result, null);
    expect(find.byType(LinkScreen), findsOneWidget);
    changes.add({'type': 'linked'});
    await t.pump();
    await t.pump(const Duration(seconds: 1));
    expect(result, true);
  });
}
