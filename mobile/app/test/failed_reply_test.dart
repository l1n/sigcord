// A reply that couldn't be sent: a tap on the line of what it answers goes
// there, in a chat and in a thread, as from one that went. On core's demo.
import 'dart:async';
import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/jump.dart' show JumpList;
import 'package:signal_guilds/messages.dart' show ChannelView;
import 'package:signal_guilds/native.dart' show Guild, NativeError;
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';
import 'package:signal_guilds/threads.dart' show ThreadScreen;

import 'core_demo.dart';

class _Guild extends Fake implements Guild {
  _Guild(this.core);
  final CoreDemo core;
  final changesOut = StreamController<Json>.broadcast(sync: true);
  @override
  Stream<Json> get changes => changesOut.stream;
  @override
  Future<dynamic> call(String method, [Json params = const {}]) async {
    try {
      return core.call(method, params);
    } on StateError catch (e) {
      throw NativeError(e.message);
    }
  }

  @override
  Future<dynamic> callApart(String method, [Json params = const {}]) => call(method, params);
}

void main() {
  late CoreDemo core;
  late _Guild guild;
  late GuildStore store;
  late String group;

  setUp(() {
    core = CoreDemo.start();
    guild = _Guild(core);
    store = GuildStore(guild, demo: true);
    group = core.channel('general');
  });
  tearDown(() => core.stop());

  Future<void> settle(WidgetTester tester) async {
    for (var i = 0; i < 8; i++) {
      await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 5)));
      await tester.pump(const Duration(milliseconds: 100));
    }
  }

  int send(String text) {
    final at = core.call('start_text', {'group': group, 'text': text}) as int;
    core.call('send_outcome', {'group': group, 'sent_at': at});
    return at;
  }

  Json row(int at) => (core.call('messages', {'group': group, 'limit': 500}) as List).cast<Json>().firstWhere((m) => m['sent_at'] == at);

  Future<void> failed(int at) async {
    while ((row(at)['sending'] as Map?)?['stage'] != 'failed') {
      sleep(const Duration(milliseconds: 5));
    }
  }

  /// The one flashing, by what it says.
  String? flashing(WidgetTester tester) => tester.widget<JumpList>(find.byType(JumpList)).jumps.flashing;

  Future<void> show(WidgetTester tester, Widget Function() screen) async {
    tester.view.physicalSize = const Size(412, 915);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: screen()));
    await settle(tester);
  }

  void trouble() => core.call('demo_send_trouble', {
        'plan': [
          [0, true]
        ]
      });

  Future<void> close(WidgetTester tester) async {
    await tester.pumpWidget(const SizedBox());
    await tester.pump(const Duration(minutes: 1));
    tester.takeException();
  }

  for (final after in [3, 12, 120]) {
    testWidgets('in a chat, $after messages up', (tester) async {
      final asked = send('which owl was it?');
      final me = row(asked)['author'];
      for (var i = 0; i < after; i++) {
        send('line $i');
      }
      store.serverId = core.server;
      await tester.runAsync(() => store.openGroup(group, server: core.server));
      await show(tester, () => Scaffold(body: ListenableBuilder(listenable: store, builder: (_, __) => ChannelView(store: store))));
      // Sent from here: it shows at once, and then says it didn't go.
      trouble();
      store.setReply(row(asked));
      await tester.enterText(find.byType(TextField), 'the small one');
      await tester.pump();
      await tester.tap(find.byTooltip('Send'));
      await settle(tester);
      final reply = (core.call('messages', {'group': group, 'limit': 1}) as List).last as Map;
      expect(reply['body'], 'the small one');
      await failed(reply['sent_at'] as int);
      // As core says it: the row may have been drawn while it was on its way.
      guild.changesOut.add({'type': 'upload', 'group': group, 'sent_at': reply['sent_at'], 'sending': row(reply['sent_at'] as int)['sending']});
      guild.changesOut.add({'type': 'messages', 'group': group});
      await settle(tester);
      expect(find.textContaining("Couldn't send", findRichText: true), findsWidgets);
      await tester.tap(find.byKey(const ValueKey('quote')).first);
      await settle(tester);
      expect(flashing(tester), '$me:$asked');
      expect(find.textContaining('which owl was it?', findRichText: true).hitTestable(), findsWidgets);
      await close(tester);
    });
  }

  testWidgets('in a thread', (tester) async {
    final asked = send('owls tonight?');
    final me = row(asked)['author'];
    final id = core.call('create_thread', {'group': group, 'author': me, 'sent_at': asked, 'name': 'Owls'});
    int say(String text, [int? to]) => core.call('start_in_thread', {
          'server': core.server,
          'id': id,
          'text': text,
          if (to != null) ...{
            'group': group,
            'reply_to': {'author': me, 'sent_at': to}
          }
        }) as int;
    List<Json> there() => (core.call('thread_messages', {'server': core.server, 'id': id}) as List).cast<Json>();
    Json of(int at) => there().firstWhere((m) => m['sent_at'] == at);
    final which = say('by the river?');
    for (var i = 0; i < 40; i++) {
      final at = say('line $i');
      while (of(at)['sending'] != null) {
        sleep(const Duration(milliseconds: 5));
      }
    }
    trouble();
    final reply = say('yes, there', which);
    while ((of(reply)['sending'] as Map?)?['stage'] != 'failed') {
      sleep(const Duration(milliseconds: 5));
    }
    store.serverId = core.server;
    final thread = (core.call('threads', {'group': group}) as List).cast<Json>().firstWhere((t) => t['id'] == id);
    await show(tester, () => ThreadScreen(store: store, thread: thread));
    final jumps = tester.widget<JumpList>(find.byType(JumpList)).jumps;
    unawaited(jumps.toNewest(animate: false));
    await settle(tester);
    await tester.tap(find.byKey(const ValueKey('quote')).last);
    await settle(tester);
    expect(jumps.flashing, '$me:$which');
    expect(find.textContaining('by the river?', findRichText: true).hitTestable(), findsWidgets);
    await close(tester);
  });
}
