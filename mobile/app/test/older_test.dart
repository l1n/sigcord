// What heads a chat: its welcome only where it's known to begin, and core's
// line otherwise (guild_core::above; docs/design/history-for-new-members.md,
// What's above). On core's demo, in the real store.
import 'dart:async';
import 'dart:io' show sleep;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/jump.dart';
import 'package:signal_guilds/messages.dart' show ChannelView, HistoryPagingRow;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/pure.dart';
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
  late _Guild guild;
  setUp(() {
    core = CoreDemo.start();
    guild = _Guild(core);
  });
  tearDown(() => core.stop());

  List<Object?> bodies(String group) => [for (final m in core.call('messages', {'group': group, 'limit': 5000}) as List) (m as Map)['body']];

  T until<T>(String what, T? Function() got) {
    for (var i = 0; i < 4000; i++) {
      if (got() case final T v when v != false) return v;
      sleep(const Duration(milliseconds: 5));
    }
    throw StateError('never: $what');
  }

  Future<GuildStore> shown(WidgetTester tester, String group, String server) async {
    tester.view.physicalSize = const Size(412, 915);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final store = GuildStore(guild, demo: true)..serverId = server;
    await tester.runAsync(() => store.openGroup(group, server: server));
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: Scaffold(body: ListenableBuilder(listenable: store, builder: (_, __) => ChannelView(store: store))),
    ));
    return store;
  }

  /// What core has changed by now, in the store and drawn.
  Future<void> settle(WidgetTester tester, GuildStore store) async {
    await tester.runAsync(() => store.reload());
    await tester.runAsync(() => store.selectChannel(store.channel!));
    for (var i = 0; i < 4; i++) {
      await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 2)));
      await tester.pump(const Duration(milliseconds: 100));
    }
  }

  Future<void> done(WidgetTester tester) async {
    await tester.pumpWidget(const SizedBox());
    await tester.pump(const Duration(minutes: 1));
    tester.takeException();
  }

  // Nothing of it was ever asked for: no message here had come as shared
  // history.
  testWidgets('a past copied under a page of newer posts is there to read', (tester) async {
    final general = core.channel('general');
    core.call('demo_past', {'group': general, 'old': 150, 'since': 210});
    until('the posts since', () => bodies(general).contains('since 210'));
    expect(bodies(general), isNot(contains('old 150')), reason: 'a page of its latest has none');

    final store = await shown(tester, general, core.server);
    await settle(tester, store);
    final list = find.byType(JumpList);
    final p = tester.widget<JumpList>(list).jumps.controller.position;
    final welcome = find.text(Pure.chatWelcome('text', 'general')['title'] as String, findRichText: true);
    for (var i = 0; store.messages.first['body'] != 'old 1'; i++) {
      expect(i, lessThan(200));
      expect(welcome, findsNothing);
      p.jumpTo(p.maxScrollExtent);
      await tester.pump();
      await tester.drag(list, const Offset(0, 300));
      await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 50)));
      await settle(tester, store);
    }
    // The list finds out how long it is as it's drawn.
    for (var i = 0; i < 10 && welcome.evaluate().isEmpty; i++) {
      p.jumpTo(p.maxScrollExtent);
      await tester.pump(const Duration(milliseconds: 100));
    }
    expect(welcome, findsOneWidget);
    expect(find.byType(HistoryPagingRow), findsNothing);

    // Opened anew it has a page of them: what's above those is here, so
    // nothing is said there.
    final again = await shown(tester, general, core.server);
    await settle(tester, again);
    expect(again.messages.first['body'], isNot('old 1'));
    final q = tester.widget<JumpList>(list).jumps.controller.position;
    for (var i = 0; i < 10; i++) {
      q.jumpTo(q.maxScrollExtent);
      await tester.pump(const Duration(milliseconds: 100));
    }
    expect(find.text(again.messages.first['body'] as String, findRichText: true), findsOneWidget, reason: 'the top of what it has');
    expect(welcome, findsNothing);
    expect(find.byType(HistoryPagingRow), findsNothing);
    await done(tester);
  });

  testWidgets("what was shared isn't where it begins", (tester) async {
    core.call('set_invites', {'server': core.server, 'mode': 'approval'});
    final link = until('a link', () {
      try {
        return (core.call('demo.invites') as Map)['link'] as String?;
      } on StateError {
        return null;
      }
    });
    core.call('join_by_link', {'url': link});
    final sid = core.call('demo.welcome') as String;
    String? group() => [
          for (final c in (core.call('channels', {'server': sid}) as Map)['categories'] as List)
            for (final ch in c['channels'] as List)
              if (ch['name'] == 'general') ch['group'] as String,
        ].firstOrNull;
    final general = until('its channel', group);
    until('what was shared', () => (core.call('messages', {'group': general, 'limit': 50}) as List).any((m) => (m as Map)['imported'] == true));

    final store = await shown(tester, general, sid);
    await settle(tester, store);
    final welcome = find.text(Pure.chatWelcome('text', 'general')['title'] as String, findRichText: true);
    String line() => tester.widget<HistoryPagingRow>(find.byType(HistoryPagingRow)).line;
    expect(welcome, findsNothing);
    expect(line(), Pure.chat('message', 'all_shared'));
    // Someone else may have more.
    await tester.runAsync(store.reachedTop);
    await tester.pump();
    expect(line(), Pure.chat('message', 'asking_older'));
    expect(find.byType(CircularProgressIndicator), findsOneWidget);
    until("that it's all", () => (core.call('above', {'group': general}) as Map)['asking'] == false);
    await settle(tester, store);
    expect(line(), Pure.chat('message', 'all_shared'));
    expect(welcome, findsNothing);
    await done(tester);
  });
}
