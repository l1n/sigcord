// The inbox (inbox.dart): recent mentions everywhere, unread ones marked,
// Jump and Mark all read; opening a chat at the message jumped to
// (jump.dart's JumpList); and Android's back in a chat reached by a jump
// (trays.dart's chatBack). The native library isn't loaded under
// `flutter test`: core's `inbox` and `mark_inbox_read` are faked
// (guild-core and guild-ffi test what they find).
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/inbox.dart';
import 'package:signal_guilds/jump.dart';
import 'package:signal_guilds/store.dart' show Json;
import 'package:signal_guilds/theme.dart';
import 'package:signal_guilds/trays.dart';

Json mention(String chat, String body,
        {String? server, String kind = 'me', bool unread = false, String chatKind = 'text', String? thread, String group = 'g1', int at = 1000}) =>
    {
      'message': {'group': group, 'author': 'ada', 'author_name': 'Ada', 'sent_at': at, 'body': body},
      'kind': kind,
      'server': server == null ? null : 's1',
      'server_name': server,
      'chat': chat,
      'chat_kind': chatKind,
      'thread': thread == null ? null : 't1',
      'thread_name': thread,
      'unread': unread,
    };

/// Core's side: the mentions it has, and what was asked.
class FakeCore {
  FakeCore(this.items);
  List<Json> items;
  final asked = <String>[];

  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    asked.add(method);
    switch (method) {
      case 'inbox':
        return items;
      case 'mark_inbox_read':
        final n = items.where((i) => i['unread'] == true).map((i) => (i['message'] as Json)['group']).toSet().length;
        items = [for (final i in items) {...i, 'unread': false}];
        return n;
    }
    throw StateError('unexpected $method');
  }
}

Widget app(Widget home) => MaterialApp(debugShowCheckedModeBanner: false, theme: buildTheme(), home: home);

void main() {
  test('where a mention is, and why it is here', () {
    expect(inboxWhere(mention('general', 'x', server: 'Night Owls')), '#general · Night Owls');
    expect(inboxWhere(mention('general', 'x', server: 'Night Owls', thread: 'Plans')), '#general › Plans · Night Owls');
    expect(inboxWhere(mention('lounge', 'x', server: 'Night Owls', chatKind: 'voice')), 'lounge · Night Owls');
    expect(inboxWhere(mention('Family', 'x', chatKind: 'group')), 'Family');
    expect(mentionWhy(mention('a', 'x', kind: 'reply')), 'replied to you');
    expect(mentionWhy(mention('a', 'x', kind: 'role')), 'your role');
    expect(mentionWhy(mention('a', 'x', kind: 'everyone')), 'everyone');
    expect(mentionWhy(mention('a', 'x')), isNull);
    // The rail's "@" counts every server's unread mentions, Home's too.
    expect(inboxBadge([{'id': 'home', 'mentions': 1}, {'id': 's1', 'mentions': 3}, {'id': 's2'}]), 4);
  });

  group('the inbox', () {
    testWidgets('lists mentions newest first with where, who and what; unread ones are marked', (tester) async {
      final core = FakeCore([
        mention('general', 'hey @You look', server: 'Night Owls', unread: true, at: 3000),
        mention('Family', 'answering you', kind: 'reply', chatKind: 'group', group: 'g2', at: 2000),
        mention('general', 'in the thread', server: 'Night Owls', thread: 'Plans', at: 1000),
      ]);
      await tester.pumpWidget(app(InboxScreen(call: core.call, onJump: (_) {})));
      await tester.pumpAndSettle();
      expect(core.asked, ['inbox']);
      expect(find.text('#general · Night Owls'), findsOneWidget);
      expect(find.text('Family'), findsOneWidget);
      expect(find.text('#general › Plans · Night Owls'), findsOneWidget);
      expect(find.text('replied to you'), findsOneWidget);
      expect(find.text('Ada'), findsNWidgets(3));
      expect(find.text('hey @You look'), findsOneWidget);
      // Newest first, as core gave them.
      expect(tester.getTopLeft(find.text('hey @You look')).dy, lessThan(tester.getTopLeft(find.text('answering you')).dy));

      // Only the unread one has the dot and the mention tint and bar.
      expect(find.byKey(const ValueKey('inbox-unread')), findsOneWidget);
      Decoration? deco(int i) =>
          tester.widget<Container>(find.descendant(of: find.byKey(ValueKey('inbox-row-$i')), matching: find.byType(Container)).first).decoration;
      final unread = deco(0) as BoxDecoration?;
      expect(unread?.color, Palette.mentionBar.withAlpha(0x1A));
      expect((unread?.border as Border?)?.left.color, Palette.mentionBar);
      expect(deco(1), isNull);
    });

    testWidgets('Jump, or a tap on the row, goes to that mention', (tester) async {
      final core = FakeCore([
        mention('general', 'first', server: 'Night Owls', unread: true, at: 3000),
        mention('Family', 'second', chatKind: 'group', group: 'g2', at: 2000),
      ]);
      final jumped = <Json>[];
      await tester.pumpWidget(app(InboxScreen(call: core.call, onJump: jumped.add)));
      await tester.pumpAndSettle();
      await tester.tap(find.descendant(of: find.byKey(const ValueKey('inbox-row-0')), matching: find.byKey(const ValueKey('inbox-jump'))));
      await tester.tap(find.text('second'));
      await tester.pumpAndSettle();
      expect([for (final j in jumped) (j['message'] as Json)['body']], ['first', 'second']);
    });

    testWidgets('Mark all read asks core, then shows them read; with nothing unread it is off', (tester) async {
      final core = FakeCore([
        mention('general', 'one', server: 'Night Owls', unread: true, at: 3000),
        mention('Family', 'two', chatKind: 'group', group: 'g2', unread: true, at: 2000),
      ]);
      await tester.pumpWidget(app(InboxScreen(call: core.call, onJump: (_) {})));
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('inbox-unread')), findsNWidgets(2));
      await tester.tap(find.byKey(const ValueKey('inbox-mark-read')));
      await tester.pumpAndSettle();
      expect(core.asked, ['inbox', 'mark_inbox_read', 'inbox']);
      expect(find.byKey(const ValueKey('inbox-unread')), findsNothing);
      expect(find.text('one'), findsOneWidget, reason: 'read mentions stay listed');
      final button = tester.widget<TextButton>(find.byKey(const ValueKey('inbox-mark-read')));
      expect(button.onPressed, isNull);
    });

    testWidgets('no mentions: says what will show up', (tester) async {
      await tester.pumpWidget(app(InboxScreen(call: FakeCore([]).call, onJump: (_) {})));
      await tester.pumpAndSettle();
      expect(find.text('No recent mentions'), findsOneWidget);
    });
  });

  group('opening at a message', () {
    const rowHeight = 60.0;
    List<Json> msgs(int n) => [for (var i = 0; i < n; i++) {'author': 'a', 'sent_at': 1000 + i, 'body': 'message $i'}];

    Future<ChatJumps> open(WidgetTester tester, {String? jumpTo, String? newKey, Object visit = 1}) async {
      final jumps = ChatJumps();
      addTearDown(jumps.dispose);
      final m = msgs(80);
      await tester.pumpWidget(app(Scaffold(
        body: JumpList(
          jumps: jumps,
          messages: m,
          visit: visit,
          jumpTo: jumpTo,
          newKey: newKey,
          row: (context, i) => SizedBox(height: rowHeight, child: Text(m[i]['body'] as String)),
        ),
      )));
      await tester.pumpAndSettle();
      return jumps;
    }

    bool onScreen(WidgetTester tester, String text) {
      final f = find.text(text);
      if (f.evaluate().isEmpty) return false;
      final r = tester.getRect(f), l = tester.getRect(find.byType(ListView));
      return r.top >= l.top - 1 && r.bottom <= l.bottom + 1;
    }

    testWidgets('a chat opened from the inbox opens at the message, flashed, not at its NEW line', (tester) async {
      final jumps = await open(tester, jumpTo: 'a:1005', newKey: 'a:1070');
      expect(onScreen(tester, 'message 5'), isTrue);
      expect(onScreen(tester, 'message 70'), isFalse);
      expect(jumps.flashing, 'a:1005');
      await tester.pump(ChatJumps.flashFor);
      await tester.pumpAndSettle();
      expect(jumps.flashing, isNull);
    });

    testWidgets('a message the list does not have: the chat opens as usual', (tester) async {
      final jumps = await open(tester, jumpTo: 'a:1', newKey: 'a:1070');
      expect(onScreen(tester, 'message 70'), isTrue);
      expect(jumps.flashing, isNull);
    });

    testWidgets('a thread (oldest first) opened from the inbox shows the message, flashed', (tester) async {
      final jumps = ChatJumps(reverse: false);
      addTearDown(jumps.dispose);
      final m = msgs(80);
      // As the thread screen draws it: a visit only when there's a message to show.
      await tester.pumpWidget(app(Scaffold(
        body: JumpList(
          jumps: jumps,
          messages: m,
          visit: 'jump',
          jumpTo: 'a:1060',
          present: false,
          row: (context, i) => SizedBox(height: rowHeight, child: Text(m[i]['body'] as String)),
        ),
      )));
      await tester.pumpAndSettle();
      expect(onScreen(tester, 'message 60'), isTrue);
      expect(onScreen(tester, 'message 0'), isFalse);
      expect(jumps.flashing, 'a:1060');
      await tester.pump(ChatJumps.flashFor);
      await tester.pumpAndSettle();
    });

    testWidgets('the chat already open: a new visit goes to the message', (tester) async {
      final jumps = ChatJumps();
      addTearDown(jumps.dispose);
      final m = msgs(80);
      Widget list(Object visit, String? to) => app(Scaffold(
            body: JumpList(
              jumps: jumps,
              messages: m,
              visit: visit,
              jumpTo: to,
              row: (context, i) => SizedBox(height: rowHeight, child: Text(m[i]['body'] as String)),
            ),
          ));
      await tester.pumpWidget(list(1, null));
      await tester.pumpAndSettle();
      expect(onScreen(tester, 'message 79'), isTrue);
      await tester.pumpWidget(list(2, 'a:1010'));
      await tester.pumpAndSettle();
      expect(onScreen(tester, 'message 10'), isTrue);
      expect(jumps.flashing, 'a:1010');
      await tester.pump(ChatJumps.flashFor);
      await tester.pumpAndSettle();
    });
  });

  group('back in a chat', () {
    /// The home screen's chat over its trays, with its back handling.
    Future<(GlobalKey<TraysState>, List<String>)> pump(WidgetTester tester, {required bool jumped}) async {
      final trays = GlobalKey<TraysState>();
      final went = <String>[];
      var back = jumped;
      await tester.pumpWidget(app(Trays(
        key: trays,
        left: const Text('channels'),
        right: const Text('members'),
        child: Builder(
          builder: (context) => PopScope(
            canPop: false,
            onPopInvokedWithResult: (didPop, _) {
              if (!didPop) {
                chatBack(trays.currentState, () async {
                  if (!back) return false;
                  back = false;
                  went.add('previous chat');
                  return true;
                });
              }
            },
            child: const Scaffold(body: Text('chat')),
          ),
        ),
      )));
      await tester.pumpAndSettle();
      return (trays, went);
    }

    testWidgets('a tray that is out closes first', (tester) async {
      final (trays, went) = await pump(tester, jumped: true);
      trays.currentState!.openDrawer();
      await tester.pumpAndSettle();
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      expect(trays.currentState!.value, 0);
      expect(went, isEmpty);
      trays.currentState!.openEndDrawer();
      await tester.pumpAndSettle();
      await chatBack(trays.currentState, () async => fail('a tray was out'));
      await tester.pumpAndSettle();
      expect(trays.currentState!.value, 0);
    });

    testWidgets('reached by a jump: back returns to the chat before, once; then it opens the channels', (tester) async {
      final (trays, went) = await pump(tester, jumped: true);
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      expect(went, ['previous chat']);
      expect(trays.currentState!.isDrawerOpen, isFalse, reason: 'the channel list stays shut');
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      expect(went, ['previous chat']);
      expect(trays.currentState!.isDrawerOpen, isTrue);
    });

    testWidgets('opened by hand: back opens the channels, as before', (tester) async {
      final (trays, went) = await pump(tester, jumped: false);
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      expect(went, isEmpty);
      expect(trays.currentState!.isDrawerOpen, isTrue);
    });
  });
}
