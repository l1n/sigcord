// While no account is open (lib/shut.dart): what's typed in a notification
// isn't dropped unsaid, and with no account here nothing outside the app
// shows whom an old one knew.

import 'package:flutter/foundation.dart' show TargetPlatform, defaultTargetPlatform;
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/app_lock.dart' show AppLock;
import 'package:signal_guilds/main.dart' show StartScreen;
import 'package:signal_guilds/map_widgets.dart' show MapWidgets;
import 'package:signal_guilds/notify.dart' show NativeNotify, Notifier;
import 'package:signal_guilds/shut.dart';

const missing = {
  'screen': {'title': 'Can’t open your messages', 'text': '', 'passes': false, 'buttons': []},
};
const reply = {'kind': 'reply', 'group': 'g1', 'id': 7, 'text': 'on my way'};
const read = {'kind': 'read', 'group': 'g1', 'id': 7};

void main() {
  final messenger = TestWidgetsFlutterBinding.ensureInitialized().defaultBinaryMessenger;
  final calls = <MethodCall>[], widgets = <MethodCall>[];
  final up = <int>{};
  var queued = <Object>[];

  setUp(() {
    calls.clear();
    widgets.clear();
    up.clear();
    queued = [];
    messenger.setMockMethodCallHandler(NativeNotify.ch, (c) async {
      calls.add(c);
      if (c.method == 'show') up.add((c.arguments as Map)['id'] as int);
      if (c.method == 'cancel') up.remove((c.arguments as Map)['id']);
      if (c.method == 'up') return [for (final id in up) {'id': id}];
      if (c.method != 'takeActions') return null;
      final all = queued;
      queued = [];
      return all;
    });
    messenger.setMockMethodCallHandler(MapWidgets.ch, (c) async {
      widgets.add(c);
      return null;
    });
  });
  tearDown(() {
    Shut.opening(null);
    AppLock.instance.view = const {};
    messenger.setMockMethodCallHandler(NativeNotify.ch, null);
    messenger.setMockMethodCallHandler(MapWidgets.ch, null);
  });

  Future<void> press(MethodChannel ch, String method, Object a) =>
      messenger.handlePlatformMessage(ch.name, ch.codec.encodeMethodCall(MethodCall(method, a)), (_) {});
  Iterable<Map> shown() => calls.where((c) => c.method == 'show').map((c) => c.arguments as Map);
  final own = Notifier.idFor('reply-failed:g1'), away = Notifier.idFor('unopened');

  testWidgets('a reply while the files can’t be opened says it wasn’t sent, and what it said', (t) async {
    queued = [read, reply];
    Shut.opening(missing);
    await t.pump(const Duration(seconds: 1));
    if (defaultTargetPlatform == TargetPlatform.android) expect(up, contains(7), reason: 'long enough to be drawn');
    await t.pump(const Duration(seconds: 2));
    final said = shown().where((n) => n['id'] == own);
    expect(said, hasLength(1), reason: 'none for Mark As Read');
    expect(said.single['title'], 'Couldn’t send your reply');
    expect(said.single['body'], contains('on my way'));
    // The phone may let go of us, only once it has said so.
    final done = calls.indexWhere((c) => c.method == 'actionsDone');
    expect(done, greaterThan(calls.indexWhere((c) => c.method == 'show')));
    // Android goes on showing the reply in its chat's notification, till
    // another has taken its place.
    final chats = [for (final c in calls) if ((c.arguments as Map?)?['id'] == 7) c.method];
    expect(chats, defaultTargetPlatform == TargetPlatform.android ? ['show', 'cancel'] : isEmpty);
    expect(up, {own, away});

    // One pressed after that, and a widget's Buzz.
    final pressed = press(NativeNotify.ch, 'action', {...reply, 'text': 'five minutes'});
    await t.pump(const Duration(seconds: 3));
    await pressed;
    expect(shown().lastWhere((n) => n['id'] == own)['body'], contains('five minutes'));
    await press(MapWidgets.ch, 'buzz', {'aci': 'ada', 'n': 3});
    expect(widgets.last.method, 'buzzed');
    expect(widgets.last.arguments, {'aci': 'ada', 'n': 3, 'text': 'Not sent: open sigcord'});
  }, variant: const TargetPlatformVariant({TargetPlatform.android, TargetPlatform.iOS}));

  testWidgets('with App lock on it never says what was typed', (t) async {
    AppLock.instance.view = const {'on': true};
    queued = [reply];
    Shut.opening(missing);
    await t.pump(const Duration(seconds: 3));
    expect(shown(), isNotEmpty);
    for (final n in shown()) {
      expect('${n['body']}', isNot(contains('on my way')));
    }
  });

  testWidgets('that nothing comes in is said once, unless we’re in front, until the account opens', (t) async {
    Shut.opening(missing);
    await t.pump();
    // Tried again, or the next start: it's up already.
    Shut.opening(missing);
    await t.pump();
    final n = shown().single;
    expect((n['id'], n['title'], n['away']), (away, "sigcord can't open your messages", true));
    Shut.opening(null);
    await t.pump();
    expect(up, isEmpty);
  });

  testWidgets('an account that opens while a reply is being answered is listened for by its own', (t) async {
    queued = [reply];
    Shut.opening(missing);
    await t.pump();
    // Tried again, and it opens: MapWidgets.start.
    Shut.opening(null);
    final heard = <String>[];
    MapWidgets.ch.setMethodCallHandler((c) async => heard.add(c.method));
    addTearDown(() => MapWidgets.ch.setMethodCallHandler(null));
    await t.pump(const Duration(seconds: 3));
    await press(MapWidgets.ch, 'buzz', {'aci': 'ada', 'n': 3});
    expect(heard, ['buzz']);
    expect(shown().where((n) => n['id'] == own), hasLength(1), reason: 'it wasn’t sent all the same');
    expect(shown().where((n) => n['id'] == away), isEmpty);
  });

  testWidgets('files that take long are waited for, and no longer than the phone keeps us running', (t) async {
    const busy = {'busy': 'Encrypting: 10%'};
    // Open in time: the account answers it.
    queued = [reply];
    Shut.opening(busy);
    await t.pump(const Duration(seconds: 90));
    Shut.opening(null);
    await t.pump(const Duration(seconds: 60));
    expect(shown(), isEmpty);
    // A phone being unlocked is as good as busy.
    Shut.opening({'screen': {...missing['screen']!, 'passes': true}});
    await t.pump(const Duration(seconds: 90));
    Shut.opening(busy);
    expect(shown(), isEmpty);
    await t.pump(const Duration(seconds: 11));
    expect(shown().last['body'], contains('on my way'));
    await t.pump(const Duration(seconds: 3));
    expect(up, isNot(contains(away)), reason: 'it’s only slow');
  });

  testWidgets('no account here: the widgets, the notifications and the chats on offer go', (t) async {
    // The others the start screen waits for have nothing to say (left
    // alone they answer in real time, which this doesn't wait for).
    for (final name in ['update', 'move', 'background', 'later', 'listening']) {
      final ch = MethodChannel('signal_guilds/$name');
      messenger.setMockMethodCallHandler(ch, (_) async => null);
      addTearDown(() => messenger.setMockMethodCallHandler(ch, null));
    }
    await t.pumpWidget(const MaterialApp(home: StartScreen(release: true)));
    await t.pumpAndSettle();
    expect(widgets.map((c) => c.method), contains('clear'));
    expect(calls.map((c) => c.method), contains('forget'));
  });
}
