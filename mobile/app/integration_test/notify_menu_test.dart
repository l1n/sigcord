// On the device, on the demo (./dev itest; see itest.dart): the mute and
// notification rows of the server menu, a category's sheet and a 1:1
// chat's menu are core's (guild_core::notify_menu, through the device's
// own library), each row opening its page as a sheet, and what's picked
// there is set: the server's level, the category muted (its channels
// with it) and unmuted. notify_menu_test.dart checks the same against a
// fake core on the host.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/admin.dart' show showCategorySheet, showServerMenu;
import 'package:signal_guilds/dms.dart' show showChatMenu;
import 'package:signal_guilds/home.dart' show HomeScreen;
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/store.dart';

import 'itest.dart';

void main() {
  initBinding();

  testWidgets('core’s mute and notification rows: a server, a category and a 1:1 chat', (tester) async {
    final store = await openDemo(tester);
    final owls = store.servers.firstWhere((s) => s['name'] == 'Night Owls');
    final sid = owls['id'] as String;
    await store.selectServer(sid);
    await pumpFor(tester, const Duration(milliseconds: 500));
    BuildContext ctx() => tester.element(find.byType(HomeScreen));

    // The server menu: Mute Server, then Notification Settings.
    unawaited(showServerMenu(ctx(), store));
    await showsUp(tester, find.text('Notification Settings'));
    expect(find.text('Mute Server'), findsOneWidget);
    expect(find.text('Mute and notifications'), findsNothing, reason: 'the phone’s own row, gone');
    expect(tester.getTopLeft(find.text('Mute Server')).dy, lessThan(tester.getTopLeft(find.text('Notification Settings')).dy));
    await shot(tester, 'notify-menu-server');
    await tester.tap(find.text('Notification Settings'));
    await showsUp(tester, find.text('Only @mentions'));
    expect(find.text('Use Server Default'), findsNothing, reason: 'nothing above a server');
    await shot(tester, 'notify-menu-server-levels');
    await tester.tap(find.text('Only @mentions'));
    await pumpFor(tester, const Duration(milliseconds: 800));
    expect((await store.notifySetting(sid))['level'], 'mentions');
    await store.setNotify(sid, level: 'default');

    // Info's sheet: Mute Category's lengths; its channels go muted.
    final info = ((store.tree!['categories'] as List).cast<Json>()).firstWhere((c) => c['name'] == 'Info');
    final key = Pure.categoryTarget(sid, info['id'] as String);
    unawaited(showCategorySheet(ctx(), store, info));
    await showsUp(tester, find.text('Mute Category'));
    expect(find.text('Edit Category'), findsOneWidget, reason: 'the owner’s rows after core’s');
    await shot(tester, 'notify-menu-category');
    await tester.tap(find.text('Mute Category'));
    await showsUp(tester, find.text('For 3 Hours'));
    await shot(tester, 'notify-menu-category-lengths');
    await tester.tap(find.text('For 1 Hour'));
    await pumpFor(tester, const Duration(milliseconds: 800));
    expect((await store.notifySetting(key))['muted'], true);
    bool infoMuted() =>
        ((((store.tree!['categories'] as List).cast<Json>()).firstWhere((c) => c['name'] == 'Info')['channels'] as List).cast<Json>()).every((ch) => ch['muted'] == true);
    await pumpUntil(tester, infoMuted, 'Info’s channels muted');
    unawaited(showCategorySheet(ctx(), store, info));
    await showsUp(tester, find.text('Unmute Category'));
    expect(find.textContaining('Muted until'), findsOneWidget);
    await shot(tester, 'notify-menu-category-muted');
    await tester.tap(find.text('Unmute Category'));
    await pumpFor(tester, const Duration(milliseconds: 800));
    expect((await store.notifySetting(key))['muted'], false);

    // A 1:1 chat: only Mute @name.
    await store.selectServer('home');
    // Grace's: the demo's 1:1 chat from the start (her missed call).
    await pumpUntil(tester, () => store.homeChats.chats.any((c) => c['kind'] == 'dm' && c['name'] == 'Grace'), 'Grace’s chat in Home');
    final grace = store.homeChats.chats.firstWhere((c) => c['kind'] == 'dm' && c['name'] == 'Grace');
    unawaited(showChatMenu(ctx(), store, grace));
    await showsUp(tester, find.text('Mute @Grace'));
    expect(find.text('Notification Settings'), findsNothing);
    await shot(tester, 'notify-menu-dm');
    await tester.tapAt(const Offset(10, 10));
    await pumpFor(tester, const Duration(milliseconds: 500));
  });
}
