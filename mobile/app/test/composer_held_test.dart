// The composer's place draws core's words (guild_core::composer_note), as
// the desktop does: a timeout's gate naming the server, slowmode's note
// with the exempt note for someone who manages channels, and the box's
// hint kept to one line on a narrow phone. The session is a fake; the
// words are core's (the host library).
import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/composer_held.dart';
import 'package:signal_guilds/messages.dart' show ChannelView;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/store.dart' show GuildStore;
import 'package:signal_guilds/theme.dart';

class _Guild extends Fake implements Guild {
  final _changes = StreamController<Map<String, dynamic>>.broadcast();
  @override
  Stream<Map<String, dynamic>> get changes => _changes.stream;
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async =>
      const {'messages', 'follow_targets'}.contains(method) ? <dynamic>[] : null;
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  Future<GuildStore> open(WidgetTester tester, Map<String, dynamic> ch, {Map<String, dynamic>? tree}) async {
    final store = GuildStore(_Guild());
    await tester.runAsync(() => store.selectChannel(ch));
    if (tree != null) store.tree = tree;
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: Scaffold(body: ListenableBuilder(listenable: store, builder: (_, __) => ChannelView(store: store))),
    ));
    await tester.pump();
    return store;
  }

  testWidgets('timed out: core’s gate in place of the box, naming the server', (tester) async {
    final until = DateTime.now().add(const Duration(minutes: 10));
    final store = await open(tester, {'group': 'g1', 'name': 'general', 'kind': 'text', 'can_send': true, 'joined': true},
        tree: {'name': 'Night Owls', 'timed_out_until': until.millisecondsSinceEpoch});
    expect(store.timedOutUntil, isNotNull);
    final want = Pure.timeoutGate(until.millisecondsSinceEpoch, 'Night Owls');
    expect(want['body'], contains('Night Owls'));
    expect(find.byKey(const ValueKey('timeout-gate')), findsOneWidget);
    expect(find.text(want['title'] as String), findsOneWidget);
    expect(find.text(want['body'] as String), findsOneWidget);
    expect(find.byType(TextField), findsNothing, reason: 'no box while timed out');
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('exempt from slowmode: core’s note says so, and nothing counts down', (tester) async {
    await open(tester,
        {'group': 'g1', 'name': 'general', 'kind': 'text', 'can_send': true, 'joined': true, 'slowmode': 30, 'slowmode_exempt': true});
    expect(find.text("Slowmode is enabled, but you're exempt"), findsOneWidget);
    final tip = tester.widget<Tooltip>(find.descendant(of: find.byKey(const ValueKey('slowmode-note')), matching: find.byType(Tooltip)));
    expect(tip.message, Pure.slowmodeNote(30, 0, true)!['tip']);
    expect(find.text('Message #general'), findsOneWidget, reason: 'the box says what it always says');
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('waiting on a phone-width screen: the hint stays on one line', (tester) async {
    tester.view.physicalSize = const Size(360 * 3, 780 * 3);
    tester.view.devicePixelRatio = 3;
    addTearDown(tester.view.reset);
    await open(tester, {'group': 'g1', 'name': 'general', 'kind': 'text', 'can_send': true, 'joined': true, 'slowmode': 600, 'slowmode_wait': 90});
    final hint = find.textContaining(RegExp(r'^Wait 1m \d+s$'));
    expect(hint, findsOneWidget);
    final field = tester.widget<TextField>(find.byType(TextField));
    expect(field.decoration!.hintMaxLines, 1);
    // One line high, whatever the test font's width.
    final h = tester.getSize(hint).height;
    final line = tester.widget<Text>(hint).style?.fontSize ?? 16;
    expect(h, lessThan(line * 2), reason: 'one line, not two');
    // The note over the box counts down too, as the desktop's under its box.
    expect(find.descendant(of: find.byKey(const ValueKey('slowmode-note')), matching: find.textContaining(RegExp(r'^1m \d+s$'))), findsOneWidget);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('the gate widget alone draws core’s two lines', (tester) async {
    final until = DateTime.now().add(const Duration(hours: 1));
    await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: Scaffold(body: TimeoutGate(until: until, server: ''))));
    expect(find.textContaining('A moderator of this server timed you out.'), findsOneWidget);
    expect(find.textContaining('You\'re timed out until '), findsOneWidget);
  });

  testWidgets('the box’s hint: core’s words, the computer’s too', (tester) async {
    for (final (ch, want) in [
      ({'group': 'g1', 'name': 'Ada', 'kind': 'dm', 'can_send': true, 'joined': true}, 'Message @Ada'),
      ({'group': 'g2', 'name': 'Family', 'kind': 'group', 'can_send': true, 'joined': true}, 'Message Family'),
      ({'group': 'g3', 'name': 'Lounge', 'kind': 'voice', 'can_send': true, 'joined': true}, 'Message Lounge'),
      ({'group': 'g4', 'name': 'news', 'kind': 'announcement', 'can_send': true, 'joined': true}, 'Message #news'),
    ]) {
      await open(tester, ch);
      expect(Pure.composerPlaceholder(ch['kind'] as String, ch['name'] as String), want);
      expect(find.text(want), findsOneWidget, reason: '$ch');
      await tester.pumpWidget(const SizedBox());
    }
  });
}
