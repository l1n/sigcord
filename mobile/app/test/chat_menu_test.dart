// What a chat's menu and a channel's sheet offer, as the computer's menus
// do, from flags on the chat that core sets (guild-core's
// views/chat_flags.rs): Mark as read only with something to read, a timer
// we can't change here with what would let us, and Note to Self drawn as
// its note. A member's Kick and Ban, and a report's buttons, are red where
// their questions are (Confirm.danger). And a busy the phone's RingRTC
// sends goes through core, which writes the call's missed line as it goes
// (docs/design/calls.md, One call at a time). Against fakes.
import 'dart:async';
import 'dart:convert';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/admin.dart' show showChannelSheet, showMemberSheet;
import 'package:signal_guilds/calls.dart' show RingRtcCallService;
import 'package:signal_guilds/dms.dart' show NoteToSelfAvatar, showChatMenu;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/store.dart';
import 'package:signal_guilds/switcher.dart' show QuickSwitcher;
import 'package:signal_guilds/theme.dart' show Palette;

import 'person_rows.dart';

class _Guild extends Fake implements Guild {
  final calls = <(String, Map<String, dynamic>)>[];
  Json actions = const {};
  final changesOut = StreamController<Map<String, dynamic>>.broadcast();
  @override
  Stream<Map<String, dynamic>> get changes => changesOut.stream;

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add((method, params));
    switch (method) {
      case 'member_actions':
        return withRows(actions);
      case 'groups_in_common':
        return {'servers': [], 'groups': [], 'summary': 'No servers or groups in common'};
      case 'profile':
        return {'name': 'Linus', 'profile_name': '', 'about': '', 'about_emoji': ''};
      case 'blocked':
        return <dynamic>[];
    }
    return null;
  }

  @override
  Future<dynamic> callApart(String method, [Map<String, dynamic> params = const {}]) => call(method, params);
}

class _Store extends GuildStore {
  _Store(_Guild super.g) {
    me = 'me';
    serverId = 'home';
    tree = {'name': 'Signal', 'permissions': <dynamic>[], 'can': <String, dynamic>{}, 'caps': <String, dynamic>{}};
  }
}

Widget host(void Function(BuildContext) open) => MaterialApp(
      home: Scaffold(body: Builder(builder: (ctx) => Center(child: TextButton(onPressed: () => open(ctx), child: const Text('open'))))),
    );

void tall(WidgetTester tester) {
  tester.view.physicalSize = const Size(1080, 2400);
  tester.view.devicePixelRatio = 2.5;
  addTearDown(tester.view.reset);
}

const blockedNote = "Disappearing messages are on: each message disappears 1 hour after it's seen. Unblock Bo to change it.";

void main() {
  testWidgets('a chat’s menu: Mark as read where core says, the timer’s words, and Note to Self’s note', (tester) async {
    tall(tester);
    final g = _Guild();
    final store = _Store(g);
    Future<void> menu(Json ch) async {
      await tester.pumpWidget(const SizedBox());
      await tester.pumpWidget(host((ctx) => showChatMenu(ctx, store, ch)));
      await tester.tap(find.text('open'));
      await tester.pumpAndSettle();
    }

    // Nothing to read: no Mark as read.
    await menu({'kind': 'dm', 'peer': 'ada', 'name': 'Ada', 'group': 'g-ada', 'can_set_timer': true});
    expect(find.byKey(const ValueKey('chat-mark-read')), findsNothing);
    expect(find.byKey(const ValueKey('chat-timer-note')), findsNothing, reason: 'ours to change');
    expect(find.byType(NoteToSelfAvatar), findsNothing);
    // Something to read: there, and it reads that chat.
    await menu({'kind': 'dm', 'peer': 'ada', 'name': 'Ada', 'group': 'g-ada', 'unread': 2, 'can_mark_read': true});
    await tester.tap(find.text('Mark As Read'));
    await tester.pumpAndSettle();
    expect(g.calls.where((c) => c.$1 == 'mark_read').map((c) => c.$2), [
      {'group': 'g-ada'}
    ]);
    expect(find.text('Mark As Read'), findsNothing, reason: 'the menu closed');
    // Someone blocked, with a timer: core's words say why it can't change.
    await menu({'kind': 'dm', 'peer': 'bo', 'name': 'Bo', 'group': 'g-bo', 'blocked': true, 'can_block': true, 'disappearing': 3600, 'timer_note': blockedNote});
    expect(find.text(blockedNote), findsOneWidget);
    expect(tester.widget<ListTile>(find.byKey(const ValueKey('chat-timer-note'))).onTap, isNull, reason: 'words, not a setting');
    // Note to Self: its note in the menu's header.
    await menu({'kind': 'dm', 'peer': 'me', 'name': 'Note to Self', 'group': 'g-me', 'note_to_self': true, 'can_delete_chat': true});
    expect(find.byType(NoteToSelfAvatar), findsOneWidget);
  });

  testWidgets('the quick switcher draws Note to Self with its note too', (tester) async {
    Json person(String id, String name, {bool note = false}) =>
        {'kind': 'person', 'id': id, 'name': name, 'context': '', 'unread': 0, 'mentions': 0, 'muted': false, 'group': 'g-$id', 'note_to_self': note};
    Future<dynamic> call(String method, [Map<String, dynamic> p = const {}]) async => [person('me', 'Note to Self', note: true), person('ada', 'Ada')];
    await tester.pumpWidget(MaterialApp(home: QuickSwitcher(call: call, onPick: (_) {})));
    await tester.pumpAndSettle();
    expect(find.descendant(of: find.widgetWithText(ListTile, 'Note to Self'), matching: find.byType(NoteToSelfAvatar)), findsOneWidget);
    expect(find.byType(NoteToSelfAvatar), findsOneWidget, reason: 'Ada is a person');
  });

  testWidgets('a channel’s sheet: Mark as read and the timer’s words, as a chat’s menu', (tester) async {
    tall(tester);
    final g = _Guild();
    final store = _Store(g)..serverId = 'srv';
    Future<void> sheet(Json ch) async {
      await tester.pumpWidget(const SizedBox());
      await tester.pumpWidget(host((ctx) => showChannelSheet(ctx, store, ch)));
      await tester.tap(find.text('open'));
      await tester.pumpAndSettle();
    }

    await sheet({'id': 'c1', 'kind': 'text', 'name': 'general', 'group': 'g-general', 'joined': true});
    expect(find.text('Mark As Read'), findsNothing);
    expect(find.byKey(const ValueKey('chat-timer-note')), findsNothing);
    const note = "Disappearing messages are on: each message disappears 1 day after it's seen. Change it in the Signal app.";
    await sheet({'id': 'c1', 'kind': 'text', 'name': 'general', 'group': 'g-general', 'joined': true, 'unread': 3, 'can_mark_read': true, 'disappearing': 86400, 'timer_note': note});
    expect(find.text(note), findsOneWidget);
    await tester.tap(find.text('Mark As Read'));
    await tester.pumpAndSettle();
    expect(g.calls.where((c) => c.$1 == 'mark_read').map((c) => c.$2), [
      {'group': 'g-general'}
    ]);
  });

  testWidgets('Kick and Ban are red where their questions are', (tester) async {
    tall(tester);
    final g = _Guild();
    final store = _Store(g)..serverId = 'srv';
    Color? colour(String text) => tester.widget<Icon>(find.descendant(of: find.widgetWithText(ListTile, text), matching: find.byType(Icon))).color;
    Future<void> sheet(bool danger) async {
      g.actions = {
        'aci': 'linus',
        'kick': true,
        'ban': true,
        'roles': const [],
        'kick_confirm': {'title': 'Kick Linus from Night Owls?', 'body': '', 'action': 'Kick', 'danger': danger},
        'ban_confirm': {'title': 'Ban Linus from Night Owls?', 'body': '', 'action': 'Ban', 'danger': danger},
        'labels': {'kick': 'Kick Linus', 'ban': 'Ban Linus'},
      };
      await tester.pumpWidget(const SizedBox());
      await tester.pumpWidget(host((ctx) => showMemberSheet(ctx, store, {'aci': 'linus', 'name': 'Linus', 'roles': <dynamic>[]})));
      await tester.tap(find.text('open'));
      await tester.pumpAndSettle();
    }

    await sheet(true);
    expect((colour('Kick Linus'), colour('Ban Linus')), (Palette.danger, Palette.danger));
    await sheet(false);
    expect((colour('Kick Linus'), colour('Ban Linus')), (null, null));
  });

  testWidgets('a busy the phone’s RingRTC sends goes to core', (tester) async {
    final messenger = tester.binding.defaultBinaryMessenger;
    MockStreamHandlerEventSink? native;
    final asked = <String>[];
    messenger.setMockStreamHandler(const EventChannel('signal_guilds/calls/events'), MockStreamHandler.inline(onListen: (_, sink) {
      native = sink;
    }));
    messenger.setMockMethodCallHandler(const MethodChannel('signal_guilds/calls'), (call) async {
      asked.add(call.method);
      return call.method == 'canDeafen' ? false : null;
    });
    addTearDown(() {
      messenger.setMockMethodCallHandler(const MethodChannel('signal_guilds/calls'), null);
      messenger.setMockStreamHandler(const EventChannel('signal_guilds/calls/events'), null);
    });
    final g = _Guild();
    final s = RingRtcCallService(g);
    addTearDown(s.dispose);
    await s.start('me');
    // Calls.kt turning Ada's call away while a group call has us.
    native!.success(jsonEncode({
      'type': 'send',
      'peer': 'ada',
      'call': '18446744073709551610',
      'signal': {'kind': 'busy', 'id': '18446744073709551610'},
    }));
    await tester.pumpAndSettle();
    expect(g.calls.where((c) => c.$1 == 'call_signal_send').map((c) => c.$2), [
      {
        'peer': 'ada',
        'signal': {'kind': 'busy', 'id': '18446744073709551610'},
      }
    ]);
    expect(asked, contains('sent'), reason: 'the engine hears it went');
  });
}
