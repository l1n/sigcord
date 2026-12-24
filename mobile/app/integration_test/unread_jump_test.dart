// On the device, on the demo (./dev itest; see itest.dart): Mark Unread
// from a message's long-press sheet, a channel's menu and a chat's
// (mark_unread.dart; DESIGN.md, Navigation: Mark Unread), and the image
// viewer's Go to message staying in the server it was opened from
// (image_viewer.dart's onGoTo; the phone's went to Home until 2026-12-21).
// parity_test.dart has the pins' Jump.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/home.dart' show HomeScreen;
import 'package:signal_guilds/image_viewer.dart' show MediaViewer;
import 'package:signal_guilds/messages.dart' show MessageTile;
import 'package:signal_guilds/store.dart';

import 'itest.dart';

Finder tileOf(Json m) => find.byWidgetPredicate((w) => w is MessageTile && w.msg['sent_at'] == m['sent_at'] && w.msg['author'] == m['author']);

/// The open chat's header: a tap opens its menu (a channel's sheet, or a
/// chat's menu under Signal).
Future<void> openHeaderMenu(WidgetTester tester, String name) async {
  final title = find.descendant(of: find.byType(AppBar), matching: find.text(name));
  await showsUp(tester, title);
  await tester.tap(title.first);
  await pumpFor(tester, const Duration(milliseconds: 700));
}

Json? listed(GuildStore store, String group) => store.allChannels.where((c) => c['group'] == group).firstOrNull;

void main() {
  initBinding();

  testWidgets('Mark unread: a message from its sheet, a channel and a chat from their menus', (tester) async {
    final store = await openDemo(tester);
    await openChannel(tester, store, 'general',
        ready: () => store.messages.where((m) => m['is_me'] != true && m['deleted'] != true && m['body'] != '').length >= 3,
        what: 'messages of others');
    // Read to the end first: no NEW line.
    await store.markReadIn(store.group!);
    await openChannel(tester, store, 'general');
    final others = store.messages.where((m) => m['is_me'] != true && m['deleted'] != true && (m['body'] as String? ?? '').isNotEmpty).toList();
    final msg = others[others.length - 2];
    await reveal(tester, tileOf(msg));
    await tester.longPress(tileOf(msg).first);
    final item = find.byKey(const ValueKey('message-mark-unread'));
    await showsUp(tester, item);
    await shot(tester, 'mark-unread-sheet');
    await tester.tap(item);
    await goesAway(tester, item);
    // Its NEW line, there, and #general unread again (while it's open).
    await pumpUntil(tester, () => store.unreadMarker?['sent_at'] == msg['sent_at'], 'the NEW line at the message marked');
    await showsUp(tester, find.text('NEW'));
    await pumpUntil(tester, () => ((listed(store, store.group!)?['unread'] as int?) ?? 0) > 0, '#general counted unread again');
    await pumpFor(tester, const Duration(seconds: 2));
    expect(store.unreadMarker?['sent_at'], msg['sent_at'], reason: 'still marked while the chat is open');
    await shot(tester, 'mark-unread-message');

    // A channel with nothing to read: its menu has Mark unread, and the
    // channel stays bold while open.
    await openChannel(tester, store, 'announcements');
    await store.markReadIn(store.group!);
    await openChannel(tester, store, 'announcements');
    final ann = store.group!;
    await pumpUntil(tester, () => listed(store, ann)?['can_mark_unread'] == true, '#announcements read, with Mark unread offered');
    await openHeaderMenu(tester, 'announcements');
    final chatItem = find.byKey(const ValueKey('chat-mark-unread'));
    await showsUp(tester, chatItem);
    await shot(tester, 'mark-unread-channel-menu');
    await tester.tap(chatItem);
    await goesAway(tester, chatItem);
    await pumpUntil(tester, () => listed(store, ann)?['marked_unread'] == true, '#announcements marked unread');
    await pumpFor(tester, const Duration(seconds: 2));
    expect(listed(store, ann)?['marked_unread'], true, reason: 'held while it is open');
    // In the channel list: bold.
    await tester.tap(find.byTooltip('Open navigation menu'));
    await pumpFor(tester, const Duration(milliseconds: 800));
    await shot(tester, 'mark-unread-channel-list');
    // The next visit clears it.
    await openChannel(tester, store, 'general');
    await openChannel(tester, store, 'announcements');
    await pumpUntil(tester, () => listed(store, ann)?['marked_unread'] != true, 'the mark cleared on the next visit');

    // A chat under Signal: Family, read, then marked from its menu.
    await store.selectServer('home');
    await pumpFor(tester, const Duration(milliseconds: 600));
    final family = store.allChannels.firstWhere((c) => c['name'] == 'Family');
    await store.selectChannel(family);
    await store.markReadIn(family['group'] as String);
    await store.selectChannel(family);
    await pumpUntil(tester, () => listed(store, family['group'] as String)?['can_mark_unread'] == true, 'Family read, with Mark unread offered');
    await pumpFor(tester, const Duration(milliseconds: 500));
    await openHeaderMenu(tester, 'Family');
    await showsUp(tester, chatItem);
    await shot(tester, 'mark-unread-chat-menu');
    await tester.tap(chatItem);
    await goesAway(tester, chatItem);
    await pumpUntil(tester, () => listed(store, family['group'] as String)?['marked_unread'] == true, 'Family marked unread');
    await tester.tap(find.byTooltip('Open navigation menu'));
    await pumpFor(tester, const Duration(milliseconds: 800));
    await shot(tester, 'mark-unread-chat-list');
  });

  testWidgets('the viewer’s Go to message stays in the server', (tester) async {
    final store = await openDemo(tester);
    // Night Owls again (the test before ended in Home).
    final owls = store.servers.firstWhere((s) => s['name'] == 'Night Owls');
    await store.selectServer(owls['id'] as String);
    await openChannel(tester, store, 'general',
        ready: () => store.messages.any((m) => store.attachmentsOf(m).any((a) => a['file_name'] == 'owl-cam.png')), what: 'owl-cam.png');
    final server = store.serverId;
    expect(server, isNot('home'));
    final general = store.group;
    final pic = find.byWidgetPredicate((w) => w is Semantics && w.properties.label == 'Image owl-cam.png');
    await reveal(tester, pic);
    await tester.tap(pic.first);
    await showsUp(tester, find.byType(MediaViewer));
    await pumpFor(tester, const Duration(milliseconds: 800));
    final goTo = find.byKey(const ValueKey('viewer-goto'));
    await showsUp(tester, goTo);
    await shot(tester, 'viewer-goto');
    await tester.tap(goTo);
    await goesAway(tester, find.byType(MediaViewer));
    await pumpFor(tester, const Duration(seconds: 1));
    expect(store.serverId, server, reason: 'still in Night Owls, not Home');
    expect(store.group, general);
    expect(find.byType(HomeScreen), findsOneWidget);
    await shot(tester, 'viewer-goto-done');
  });
}
