// Delete Server (delete_server.dart, DESIGN.md, Deleting a server): the
// owner's alone, the last row of Server settings in red; its question is
// core's (through sg_pure), and its red button works only with the
// server's name typed. A member whose open server is deleted is taken
// Home. The core here is a fake that answers as the real one would.
import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/admin.dart' show showServerSettings;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/store.dart';
import 'package:signal_guilds/theme.dart' show Palette;

class _Guild extends Fake implements Guild {
  final calls = <(String, Map<String, dynamic>)>[];
  List<Json> servers = [
    {'id': 'home', 'name': 'Signal'},
    {'id': 'srv', 'name': 'Night Owls'},
  ];
  final changesOut = StreamController<Map<String, dynamic>>.broadcast();
  @override
  Stream<Map<String, dynamic>> get changes => changesOut.stream;

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add((method, params));
    switch (method) {
      case 'server_settings':
        return {'name': 'Night Owls', 'description': '', 'is_owner': true};
      case 'delete_server':
        servers = servers.where((s) => s['id'] != params['server']).toList();
        return {'finished': true};
      case 'servers':
        return servers;
      case 'channels':
        return {'name': params['server'] == 'home' ? 'Signal' : 'Night Owls', 'categories': <dynamic>[], 'can': <String, dynamic>{}, 'caps': <String, dynamic>{}};
      case 'rail' || 'events' || 'animated_emoji' || 'emoji':
        return <dynamic>[];
      case 'members':
        return {'sections': <dynamic>[]};
      case 'home':
        return {'folder': '', 'chats': <dynamic>[]};
    }
    return null;
  }
}

class _Store extends GuildStore {
  _Store(_Guild super.g, {bool owner = true}) {
    me = 'me';
    serverId = 'srv';
    servers = (guild as _Guild).servers;
    tree = {
      'name': 'Night Owls',
      'is_owner': owner,
      'can': <String, dynamic>{},
      'caps': {'overview': true, if (owner) 'delete': true},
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

Future<void> openSettings(WidgetTester tester, GuildStore store) async {
  await tester.pumpWidget(host((ctx) => showServerSettings(ctx, store)));
  await tester.tap(find.text('open'));
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('the owner’s settings end with Delete server, which asks for the name first', (tester) async {
    tall(tester);
    final g = _Guild();
    final store = _Store(g);
    await openSettings(tester, store);
    final tile = find.byKey(const ValueKey('delete-server'));
    await tester.scrollUntilVisible(tile, 200, scrollable: find.byType(Scrollable).last);
    expect(tester.widget<Text>(find.descendant(of: tile, matching: find.text('Delete server'))).style?.color, Palette.danger);
    await tester.tap(tile);
    await tester.pumpAndSettle();
    expect(find.text('Server Settings'), findsNothing, reason: 'the settings closed');

    final ask = Pure.deleteServerConfirm('Night Owls');
    expect(ask['title'], 'Delete \'Night Owls\'');
    expect(find.text(ask['title'] as String), findsOneWidget);
    expect(find.text(ask['body'] as String), findsOneWidget);
    expect(find.text(ask['label'] as String), findsOneWidget);
    final button = find.byKey(const ValueKey('confirm-action'));
    expect(find.descendant(of: button, matching: find.text('Delete Server')), findsOneWidget);
    expect(tester.widget<FilledButton>(button).style?.backgroundColor?.resolve({}), Palette.dangerFill);

    // Not the name: core's words under the box, and nothing deleted.
    await tester.enterText(find.byKey(const ValueKey('type-to-confirm')), 'night owls');
    await tester.tap(button);
    await tester.pumpAndSettle();
    expect(find.text(ask['wrong'] as String), findsOneWidget);
    expect(g.calls.where((c) => c.$1 == 'delete_server'), isEmpty);
    // Typing again clears it; the name deletes, and we go Home.
    await tester.enterText(find.byKey(const ValueKey('type-to-confirm')), 'Night Owls');
    await tester.pump();
    expect(find.text(ask['wrong'] as String), findsNothing);
    await tester.tap(button);
    await tester.pumpAndSettle();
    expect(g.calls.where((c) => c.$1 == 'delete_server').map((c) => c.$2), [
      {'server': 'srv'}
    ]);
    expect(store.serverId, 'home');
    expect(store.servers.map((s) => s['id']), ['home']);
  });

  testWidgets('Cancel deletes nothing', (tester) async {
    tall(tester);
    final g = _Guild();
    final store = _Store(g);
    await openSettings(tester, store);
    final tile = find.byKey(const ValueKey('delete-server'));
    await tester.scrollUntilVisible(tile, 200, scrollable: find.byType(Scrollable).last);
    await tester.tap(tile);
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const ValueKey('type-to-confirm')), 'Night Owls');
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(g.calls.where((c) => c.$1 == 'delete_server'), isEmpty);
    expect(store.serverId, 'srv');
  });

  testWidgets('nobody but the owner sees it', (tester) async {
    tall(tester);
    final store = _Store(_Guild(), owner: false);
    await openSettings(tester, store);
    expect(find.text('Server Settings'), findsOneWidget);
    expect(find.byKey(const ValueKey('delete-server')), findsNothing);
  });

  testWidgets('a member whose open server is deleted goes Home', (tester) async {
    final g = _Guild();
    final store = _Store(g, owner: false);
    g.servers = [g.servers.first];
    g.changesOut.add({'type': 'servers'});
    await tester.pump(const Duration(milliseconds: 500));
    await tester.pump();
    expect(store.serverId, 'home');
    expect(store.servers.map((s) => s['id']), ['home']);
  });
}
