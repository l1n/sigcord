// The link screen (lib/link_screen.dart): a code until the phone says yes,
// then that it's being set up; going back stops only a code. On an iPhone:
// the share sheet, staying awake, and a code that ran out while we were away.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/foundation.dart' show debugDefaultTargetPlatformOverride;
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:qr_flutter/qr_flutter.dart';
import 'package:signal_guilds/link_native.dart';
import 'package:signal_guilds/debug_log.dart' show NativeLog;
import 'package:signal_guilds/link_screen.dart';

void main() {
  late StreamController<Map<String, dynamic>> changes;
  late List<String> calls;
  late bool tooLate;
  bool? result;

  /// Core's message with a new code, good for [left].
  Future<void> code(WidgetTester t, String url, {Duration left = const Duration(seconds: 85)}) async {
    changes.add({'type': 'link_url', 'url': url, 'until': DateTime.now().add(left).millisecondsSinceEpoch, 'text': 'Scan this'});
    await t.pump();
  }

  Future<void> open(WidgetTester t, {Duration left = const Duration(seconds: 85)}) async {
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
    await code(t, 'sgnl://made-up', left: left);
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

  /// An iPhone, whose native side answers with [answer] (null: it has none).
  void iphone(WidgetTester t, List<MethodCall> asked, Future<Object?> Function(MethodCall)? answer) {
    debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
    final messenger = t.binding.defaultBinaryMessenger;
    if (answer == null) {
      messenger.setMockMessageHandler(LinkNative.ch.name, (_) async => null);
    } else {
      messenger.setMockMethodCallHandler(LinkNative.ch, (c) {
        asked.add(c);
        return answer(c);
      });
    }
    addTearDown(() => messenger.setMockMessageHandler(LinkNative.ch.name, null));
  }

  Future<void> share(WidgetTester t) async {
    await t.ensureVisible(find.text('Show on my computer'));
    await t.tap(find.text('Show on my computer'));
    await t.pump();
  }

  testWidgets('an iPhone shares a fresh code by its share sheet, and stays awake for it', (t) async {
    final asked = <MethodCall>[];
    iphone(t, asked, (_) async => true);
    await open(t);
    expect((asked.single.method, (asked.single.arguments as Map)['on']), ('hold', true));
    expect(find.textContaining('Choose Signal, then Note to Self'), findsOneWidget);
    await share(t);
    // The code there was stopped working with the new one asked for.
    expect(find.byType(QrImageView), findsNothing);
    expect(calls, ['link', 'link']);
    await code(t, 'sgnl://fresh');
    expect((asked.last.method, (asked.last.arguments as Map)['text']), ('share', 'sgnl://fresh'));
    await code(t, 'sgnl://later');
    expect(asked.length, 2);
    await back(t);
    expect((asked.last.method, (asked.last.arguments as Map)['on']), ('hold', false));
    debugDefaultTargetPlatformOverride = null;
  });

  testWidgets('a code that can’t be shared says so, and the button works again', (t) async {
    for (final (answer, why) in [
      (null, 'This version of sigcord can’t share it.'),
      ((MethodCall c) async => c.method == 'share' ? throw PlatformException(code: 'share', message: 'No room.') : null, 'No room.'),
    ]) {
      iphone(t, [], answer);
      await open(t);
      await share(t);
      await code(t, 'sgnl://fresh');
      await t.pump();
      expect(find.text('It couldn’t be shared. $why'), findsOneWidget);
      final n = calls.length;
      await share(t);
      expect(calls.length, n + 1);
      expect(find.textContaining('couldn’t be shared'), findsNothing);
      await t.pumpWidget(const SizedBox());
    }
    debugDefaultTargetPlatformOverride = null;
  });

  testWidgets('a share given up on for an error doesn’t come with the next code', (t) async {
    final asked = <MethodCall>[];
    iphone(t, asked, (_) async => true);
    await open(t);
    await share(t);
    changes.add({'type': 'error', 'text': 'linking failed: no network'});
    await t.pump();
    await t.tap(find.text('Try again'));
    await t.pump();
    await code(t, 'sgnl://again');
    expect([for (final c in asked) c.method], ['hold']);
    debugDefaultTargetPlatformOverride = null;
  });

  testWidgets('what goes wrong is in the debug log, for whoever is sent it', (t) async {
    final log = <String>[];
    NativeLog.heard = (tag, msg) => log.add('$tag: $msg');
    addTearDown(() => NativeLog.heard = null);
    iphone(t, [], (c) async => c.method == 'share' ? throw PlatformException(code: 'share', message: 'No room.') : null);
    await open(t);
    changes.add({'type': 'error', 'text': 'linking failed: no network'});
    await t.pump();
    await t.tap(find.text('Try again'));
    await t.pump();
    await code(t, 'sgnl://again');
    await share(t);
    await code(t, 'sgnl://fresh');
    await t.pump();
    expect(log, ['link: linking failed: no network', 'link: the code was not shared: No room.']);
    debugDefaultTargetPlatformOverride = null;
  });

  Future<void> away(WidgetTester t) async {
    for (final s in [AppLifecycleState.inactive, AppLifecycleState.hidden, AppLifecycleState.paused, AppLifecycleState.hidden, AppLifecycleState.inactive, AppLifecycleState.resumed]) {
      t.binding.handleAppLifecycleStateChanged(s);
    }
    await t.pump();
  }

  testWidgets('back to a code that ran out: it’s gone, and a new one asked for', (t) async {
    await open(t, left: const Duration(seconds: -1));
    await away(t);
    expect(find.byType(QrImageView), findsNothing);
    expect(calls, ['link']);
    await t.pump(const Duration(seconds: 5));
    expect(calls, ['link', 'link']);
    // One that still works stays.
    await code(t, 'sgnl://new');
    await away(t);
    await t.pump(const Duration(seconds: 5));
    expect(find.byType(QrImageView), findsOneWidget);
    expect(calls, ['link', 'link']);
    // Its connection turns out dead: a new one again, but an error after that is one.
    changes.add({'type': 'error', 'text': 'linking failed: closed'});
    expect(calls, ['link', 'link', 'link']);
    changes.add({'type': 'error', 'text': 'linking failed: closed'});
    await t.pump();
    expect(find.text('linking failed: closed'), findsOneWidget);
    expect(calls, ['link', 'link', 'link']);
  });

  testWidgets('back after the phone said yes: no new code', (t) async {
    await open(t, left: const Duration(seconds: -1));
    await away(t);
    changes.add({'type': 'link_registered', 'text': 'Linked. Setting up…'});
    await t.pump(const Duration(seconds: 5));
    expect(find.text('Linked. Setting up…'), findsOneWidget);
    expect(calls, ['link']);
  });
}
