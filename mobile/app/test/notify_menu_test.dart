// The mute and notification rows of the phone's sheets, from core
// (guild_core::notify_menu through Pure.notifyMenu), as the computer's
// menus draw them: a server's menu has Mute Server and Notification
// Settings (it had one "Mute and notifications" row), a channel's levels
// first follow its category, a category's sheet is everyone's for its
// rows (core's key for it), and a 1:1 chat has only Mute @name. Against a
// fake core; the rows come from the host library.
import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/admin.dart' show showCategorySheet, showChannelSheet, showServerMenu;
import 'package:signal_guilds/dms.dart' show showChatMenu;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/store.dart';

class _Guild extends Fake implements Guild {
  final calls = <(String, Map<String, dynamic>)>[];
  Json notify = const {'level': 'default', 'muted': false, 'forever': false};
  final changesOut = StreamController<Map<String, dynamic>>.broadcast();
  @override
  Stream<Map<String, dynamic>> get changes => changesOut.stream;

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add((method, params));
    switch (method) {
      case 'notify_setting':
        return notify;
      case 'groups_in_common':
        return {'servers': [], 'groups': [], 'summary': 'No servers or groups in common'};
      case 'blocked':
        return <dynamic>[];
      case 'server_settings':
        return {'name': 'Night Owls', 'description': '', 'icon_emoji': null};
    }
    return null;
  }

  @override
  Future<dynamic> callApart(String method, [Map<String, dynamic> params = const {}]) => call(method, params);
}

class _Store extends GuildStore {
  _Store(_Guild super.g, {Json can = const {}}) {
    me = 'me';
    serverId = 'srv';
    tree = {
      'name': 'Night Owls',
      'can': can,
      'caps': <String, dynamic>{},
      'permissions': <dynamic>[],
      'categories': [
        {
          'id': null,
          'name': '',
          'channels': [
            {'group': 'g-loose', 'name': 'welcome', 'kind': 'text'}
          ]
        },
        {
          'id': 'cat1',
          'name': 'Text',
          'channels': [
            {'group': 'g1', 'name': 'general', 'kind': 'text'}
          ]
        },
      ],
    };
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

Future<void> open(WidgetTester tester, void Function(BuildContext) sheet) async {
  await tester.pumpWidget(const SizedBox());
  await tester.pumpAndSettle();
  await tester.pumpWidget(host(sheet));
  await tester.tap(find.text('open'));
  await tester.pumpAndSettle();
}

/// The texts of [labels] drawn, top to bottom.
List<String> drawn(WidgetTester tester, List<String> labels) {
  final shown = [for (final l in labels) if (find.text(l).evaluate().isNotEmpty) l];
  shown.sort((a, b) => tester.getTopLeft(find.text(a)).dy.compareTo(tester.getTopLeft(find.text(b)).dy));
  return shown;
}

void main() {
  testWidgets('the server menu: Mute Server, then Notification Settings with the server’s levels', (tester) async {
    tall(tester);
    final g = _Guild();
    final store = _Store(g);
    await open(tester, (ctx) => showServerMenu(ctx, store));
    expect(find.text('Mute and notifications'), findsNothing, reason: 'the phone’s own row is gone');
    expect(drawn(tester, ['Mute Server', 'Unmute Server', 'Notification Settings']), ['Mute Server', 'Notification Settings']);
    await tester.tap(find.text('Notification Settings'));
    await tester.pumpAndSettle();
    expect(drawn(tester, ['Use Server Default', 'All Messages', 'Only @mentions', 'Nothing']), ['All Messages', 'Only @mentions', 'Nothing'],
        reason: 'nothing above a server');
    await tester.tap(find.text('Only @mentions'));
    await tester.pumpAndSettle();
    final set = g.calls.lastWhere((c) => c.$1 == 'set_notify').$2;
    expect((set['target'], set['level'], set['muted_until'], set['forever']), ('srv', 'mentions', null, false));
  });

  testWidgets('a channel’s sheet: its levels first follow its category, or the server when none holds it', (tester) async {
    tall(tester);
    final store = _Store(_Guild());
    await open(tester, (ctx) => showChannelSheet(ctx, store, {'group': 'g1', 'name': 'general', 'kind': 'text', 'joined': true}));
    expect(drawn(tester, ['Mute Channel', 'Notification Settings']), ['Mute Channel', 'Notification Settings']);
    await tester.tap(find.text('Notification Settings'));
    await tester.pumpAndSettle();
    expect(find.text('Use Category Default'), findsOneWidget);
    await open(tester, (ctx) => showChannelSheet(ctx, store, {'group': 'g-loose', 'name': 'welcome', 'kind': 'text', 'joined': true}));
    await tester.tap(find.text('Notification Settings'));
    await tester.pumpAndSettle();
    expect(find.text('Use Server Default'), findsOneWidget);
  });

  testWidgets('a category’s sheet is everyone’s: Mute Category mutes it under core’s key', (tester) async {
    tall(tester);
    final g = _Guild();
    final store = _Store(g);
    await open(tester, (ctx) => showCategorySheet(ctx, store, {'id': 'cat1', 'name': 'Text', 'channels': <dynamic>[]}));
    expect(drawn(tester, ['Mute Category', 'Notification Settings']), ['Mute Category', 'Notification Settings']);
    expect(find.text('Edit Category'), findsNothing, reason: 'the managers’ rows');
    await tester.tap(find.text('Mute Category'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Until I turn it back on'));
    await tester.pumpAndSettle();
    final set = g.calls.lastWhere((c) => c.$1 == 'set_notify').$2;
    expect(set['target'], Pure.categoryTarget('srv', 'cat1'));
    expect(set['forever'], true);

    // A manager has both.
    final admin = _Store(_Guild(), can: {'manage_channels': true});
    await open(tester, (ctx) => showCategorySheet(ctx, admin, {'id': 'cat1', 'name': 'Text', 'channels': <dynamic>[]}));
    expect(drawn(tester, ['Mute Category', 'Notification Settings', 'Edit Category']), ['Mute Category', 'Notification Settings', 'Edit Category']);
  });

  testWidgets('a 1:1 chat’s menu: only Mute @name; muted, Unmute @name and until when', (tester) async {
    tall(tester);
    final g = _Guild();
    final store = _Store(g)..serverId = 'home';
    final ada = {'kind': 'dm', 'peer': 'ada', 'name': 'Ada', 'group': 'g-ada'};
    await open(tester, (ctx) => showChatMenu(ctx, store, ada));
    expect(find.text('Mute @Ada'), findsOneWidget);
    expect(find.text('Notification Settings'), findsNothing, reason: 'as Discord’s and Signal’s');
    g.notify = {'level': 'default', 'muted': true, 'forever': true};
    await open(tester, (ctx) => showChatMenu(ctx, store, ada));
    expect(find.text('Unmute @Ada'), findsOneWidget);
    expect(find.text('Muted until you turn it back on'), findsOneWidget);
    await tester.tap(find.text('Unmute @Ada'));
    await tester.pumpAndSettle();
    final set = g.calls.lastWhere((c) => c.$1 == 'set_notify').$2;
    expect((set['target'], set['muted_until'], set['forever']), ('g-ada', null, false));
  });
}
