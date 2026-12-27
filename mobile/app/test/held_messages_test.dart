// Past three pages of a chat's messages, the ends far from what's read are
// let go, and come back a page at a time (held_messages.dart; DESIGN.md,
// Navigation, Keeping your place). On core's demo: a chat of a thousand.
import 'dart:async';
import 'dart:io' show sleep;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/held_messages.dart';
import 'package:signal_guilds/jump.dart';
import 'package:signal_guilds/messages.dart' show ChannelView, MessageTile;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart' show buildTheme;

import 'core_demo.dart';

class _Guild extends Fake implements Guild {
  _Guild(this.core);
  final CoreDemo core;
  final changesOut = StreamController<Json>.broadcast(sync: true);
  @override
  Stream<Json> get changes => changesOut.stream;
  @override
  Future<dynamic> call(String method, [Json params = const {}]) async => core.call(method, params);
}

void main() {
  late CoreDemo core;
  late String memes;

  List<Json> all() => (core.call('messages', {'group': memes, 'limit': 5000}) as List).cast<Json>();
  List<Object?> bodies(Iterable<Json> l) => [for (final m in l) m['body']];

  /// Ada's, one after another.
  void post(String what, int n) {
    final before = all().length;
    for (var i = 1; i <= n; i++) {
      core.call('demo_post', {'group': memes, 'text': '$what $i'});
    }
    for (var i = 0; all().length < before + n; i++) {
      if (i > 2000) throw StateError('they never came');
      sleep(const Duration(milliseconds: 5));
    }
  }

  setUp(() {
    core = CoreDemo.start();
    memes = core.channel('memes');
    post('line', 1000);
    core.call('mark_read', {'group': memes});
  });
  tearDown(() => core.stop());

  /// [held] is a run of the chat's messages, none missing in it.
  void run(List<Json> held, {bool toNewest = false}) {
    final chat = bodies(all());
    final from = chat.indexOf(held.first['body']);
    expect(bodies(held), chat.sublist(from, from + held.length));
    if (toNewest) expect(held.last['body'], chat.last);
  }

  Reading at(Json m) => (key: messageKey(m), newest: false);

  test('up to the oldest and back down, never more than three pages are here', () async {
    final h = HeldMessages(memes, (method, params) async => core.call(method, params));
    var now = (await h.now(null))!;
    expect(now, hasLength(200));
    run(now, toNewest: true);
    var most = 0;
    while (h.full) {
      final reading = now.first;
      now = (await h.older(at(reading)))!;
      run(now);
      expect(now.map(messageKey), contains(messageKey(reading)));
      most = most < now.length ? now.length : most;
    }
    expect(now.first['body'], all().first['body']);
    expect(most, lessThanOrEqualTo(600));
    expect(h.moreBelow, isTrue);

    // Someone writes: counted, and what's here stays.
    final before = bodies(now);
    post('meanwhile', 3);
    now = (await h.now(at(now.first)))!;
    expect(bodies(now), before);
    expect(h.came, 3);

    while (h.moreBelow) {
      final reading = now.last;
      now = (await h.newer(at(reading)))!;
      run(now, toNewest: !h.moreBelow);
      expect(now.map(messageKey), contains(messageKey(reading)));
      expect(now.length, lessThanOrEqualTo(600));
    }
  });

  test('a burst below keeps what is read, and lets go of the newest', () async {
    final h = HeldMessages(memes, (method, params) async => core.call(method, params));
    final reading = (await h.now(null))![20];
    post('burst', 700);
    final now = (await h.now(at(reading)))!;
    run(now);
    expect(now.length, lessThanOrEqualTo(600));
    expect(now.map(messageKey), contains(messageKey(reading)));
    expect(h.moreBelow, isTrue);
  });

  test('writing goes down to it, and a jump far back holds that part', () async {
    final h = HeldMessages(memes, (method, params) async => core.call(method, params));
    final far = all()[30];
    final depth = core.call('message_depth', {'group': memes, 'author': far['author'], 'sent_at': far['sent_at']}) as int;
    var now = (await h.to((depth: depth, sentAt: far['sent_at'] as int)))!;
    run(now);
    expect(now.length, lessThanOrEqualTo(600));
    expect(now.map(messageKey), contains(messageKey(far)));
    // What was there before we came isn't new.
    now = (await h.now(at(far)))!;
    expect(h.came, 0);
    // Ada's thousand went faster than one a millisecond: her clock is ahead.
    while (DateTime.now().millisecondsSinceEpoch <= (all().last['sent_at'] as int)) {
      sleep(const Duration(milliseconds: 20));
    }
    final mine = core.call('start_text', {'group': memes, 'text': 'mine'}) as int;
    now = (await h.now(at(far)))!;
    expect((now.last['sent_at'], h.moreBelow), (mine, false));
    run(now, toNewest: true);
  });

  // It stopped at the newest page.
  test("a 1:1 chat's older messages show too", () async {
    final store = GuildStore(_Guild(core), demo: true)..serverId = 'home';
    final chats = (core.call('channels', {'server': 'home'}) as Map)['categories'] as List;
    final dm = [for (final c in chats) for (final ch in c['channels'] as List) if (ch['kind'] == 'dm' && ch['note_to_self'] != true) ch as Map].first;
    memes = dm['group'] as String;
    for (var i = 1; i <= 250; i++) {
      final at = core.call('start_text', {'group': memes, 'text': 'ours $i'}) as int;
      core.call('send_outcome', {'group': memes, 'sent_at': at});
    }
    await store.openGroup(memes, server: 'home');
    expect(store.messages, hasLength(200));
    await store.reachedTop();
    expect(bodies(store.messages), bodies(all()));
  });

  testWidgets('scrolled to the top and back, what is read never moves', (tester) async {
    tester.view.physicalSize = const Size(412, 915);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final store = GuildStore(_Guild(core), demo: true)..serverId = core.server;
    await tester.runAsync(() => store.openGroup(memes, server: core.server));
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: Scaffold(body: ListenableBuilder(listenable: store, builder: (_, __) => ChannelView(store: store))),
    ));
    Future<void> settle() async {
      for (var i = 0; i < 6; i++) {
        await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 2)));
        await tester.pump(const Duration(milliseconds: 100));
      }
    }

    await settle();
    final list = find.byType(JumpList);
    final jumps = tester.widget<JumpList>(list).jumps;
    ScrollPosition p() => jumps.controller.position;
    Finder said(Object? what) => find.textContaining('$what', findRichText: true);

    var looked = 0;

    /// Drag by [dy], and see that what was in view went with the finger,
    /// whatever came in or went at either end.
    Future<void> drag(double dy) async {
      final middle = tester.getCenter(list);
      final finger = await tester.startGesture(middle);
      await finger.moveBy(Offset(0, dy.sign * 20)); // past the slop
      await tester.pump();
      // One that stays in view as it goes.
      Finder tile(Object? key) => find.byWidgetPredicate((w) => w is MessageTile && messageKey(w.msg) == key);
      double top(String key) => tester.getTopLeft(tile(key)).dy;
      final key = tester.widgetList<MessageTile>(find.byType(MessageTile)).map((t) => messageKey(t.msg)).firstWhere((k) => (top(k) - middle.dy + dy / 2).abs() < 60);
      final y = top(key);
      await finger.moveBy(Offset(0, dy));
      await finger.moveBy(const Offset(0, 1));
      await settle();
      looked++;
      expect(top(key) - y, closeTo(dy + 1, 1.5), reason: '$key, ${store.messages.length} held');
      await finger.up();
      await settle();
    }

    var lengths = <int>{};
    for (var i = 0; store.messages.first['body'] != all().first['body']; i++) {
      expect(i, lessThan(80));
      // Near the end of what's here, then the rest by hand.
      p().jumpTo(p().maxScrollExtent - 600);
      await settle();
      await drag(300);
      lengths.add(store.messages.length);
    }
    expect(lengths.reduce((a, b) => a > b ? a : b), lessThanOrEqualTo(600));
    expect(store.moreBelow, isNotNull);
    expect(said('viewing older messages'), findsOneWidget);
    run(store.messages);
    expect(looked, greaterThan(2));
    looked = 0;

    // Back down by hand, to the end of what's here again and again.
    for (var i = 0; store.moreBelow != null; i++) {
      expect(i, lessThan(80));
      p().jumpTo(p().minScrollExtent + 600);
      await settle();
      expect(jumps.atNewest, isFalse);
      await drag(-300);
    }
    run(store.messages, toNewest: true);
    expect(looked, greaterThan(1));
    p().jumpTo(p().minScrollExtent);
    await settle();
    expect(said('meanwhile'), findsNothing);
    expect(said('line 1000'), findsOneWidget);
    expect(find.byKey(const ValueKey('jump-to-present')), findsNothing);

    // Far up once more: Jump to present has the newest again, at once.
    for (var i = 0; store.moreBelow == null; i++) {
      expect(i, lessThan(20));
      p().jumpTo(p().maxScrollExtent - 600);
      await settle();
      await drag(300);
    }
    await tester.tap(find.byKey(const ValueKey('jump-to-present')));
    await settle();
    expect(store.moreBelow, isNull);
    expect(jumps.atNewest, isTrue);
    expect(said('line 1000'), findsOneWidget);
    await tester.pumpWidget(const SizedBox());
    await tester.pump(const Duration(minutes: 1));
    tester.takeException();
  });
}
