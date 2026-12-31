// Menus drawn by core's flags, as the computer draws them: a channel's
// Permissions is manage_roles (the overrides core takes), Channel follows
// is in the server menu for who manages channels but not the server, and
// a pinned message has Jump, and Unpin only where its can_pin says.
import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/admin.dart' show showChannelSheet, showServerMenu;
import 'package:signal_guilds/messages.dart' show showPinned;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/store.dart';

/// Four in the morning wherever this runs: the test font is wide, and 12:00 PM
/// doesn't fit beside a name in it.
final _at = DateTime(2025, 12, 15, 4).millisecondsSinceEpoch;

class _Guild extends Fake implements Guild {
  final calls = <(String, Map<String, dynamic>)>[];
  List<Json> pins = const [];
  final changesOut = StreamController<Map<String, dynamic>>.broadcast();
  @override
  Stream<Map<String, dynamic>> get changes => changesOut.stream;

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add((method, params));
    switch (method) {
      case 'pinned':
        return pins;
      case 'channel_follows':
        return <dynamic>[];
      case 'server_settings':
        return {'name': 'Night Owls', 'description': '', 'icon_emoji': null};
    }
    return null;
  }
}

class _Store extends GuildStore {
  _Store(_Guild super.g, {Json can = const {}, Json caps = const {}}) {
    me = 'me';
    serverId = 'srv';
    tree = {'name': 'Night Owls', 'can': can, 'caps': caps};
  }
}

Widget host(void Function(BuildContext) open) => MaterialApp(
      home: Scaffold(body: Builder(builder: (ctx) => Center(child: TextButton(onPressed: () => open(ctx), child: const Text('open'))))),
    );

/// Open a sheet afresh, any open before it gone.
Future<void> openFresh(WidgetTester tester, void Function(BuildContext) open) async {
  await tester.pumpWidget(const SizedBox());
  await tester.pumpAndSettle();
  await tester.pumpWidget(host(open));
  await tester.tap(find.text('open'));
  await tester.pumpAndSettle();
}

void tall(WidgetTester tester) {
  tester.view.physicalSize = const Size(1080, 2400);
  tester.view.devicePixelRatio = 2.5;
  addTearDown(tester.view.reset);
}

Json pin(String text, {required bool canPin}) => {
      'group': 'g',
      'author': 'ada',
      'author_name': 'Ada',
      'author_color': null,
      'is_me': false,
      'sent_at': _at,
      'body': text,
      'source': text,
      'spans': [
        {'kind': 'text', 'text': text}
      ],
      'reactions': const <Json>[],
      'attachments': const <Json>[],
      'actions': {'can_pin': canPin},
      'grouped': false,
    };

void main() {
  const general = {'id': 'c1', 'group': 'g', 'name': 'general', 'kind': 'text', 'joined': true};

  testWidgets('a channel’s Permissions is for who may change them (manage_roles)', (tester) async {
    tall(tester);
    Future<void> open(Json can) async {
      final store = _Store(_Guild(), can: can);
      await openFresh(tester, (ctx) => showChannelSheet(ctx, store, general));
    }

    await open({'manage_channels': true});
    // Core's words, Discord's casing (the computer's menu's too).
    expect(find.text('Edit Channel'), findsOneWidget);
    expect(find.text('Delete Channel'), findsOneWidget);
    expect(find.text('Permissions'), findsNothing, reason: 'core refuses overrides without manage_roles');
    await open({'manage_channels': true, 'manage_roles': true});
    expect(find.text('Permissions'), findsOneWidget);
  });

  testWidgets('Server settings is in the server menu by core’s caps.settings; Channel follows is in it', (tester) async {
    tall(tester);
    Future<void> open(Json caps) async {
      final store = _Store(_Guild(), caps: caps);
      await openFresh(tester, (ctx) => showServerMenu(ctx, store));
    }

    // Who manages channels but not the server: core says some page is
    // theirs (the computer opens its Integrations tab), so Server settings
    // shows, without the overview's boxes or Save.
    await open({'follows': true, 'channels': true, 'settings': true});
    // Core's name for it, Discord's: Channels Followed.
    expect(find.text('Channels Followed'), findsNothing, reason: 'not beside it any more: in it');
    await tester.tap(find.byKey(const ValueKey('menu-server-settings')));
    await tester.pumpAndSettle();
    expect(find.text('Channels Followed'), findsOneWidget);
    expect(find.text('Server name'), findsNothing);
    expect(find.text('Save'), findsNothing);
    expect(find.text('Close'), findsOneWidget);
    await open({'follows': false, 'overview': false});
    expect(find.text('Server Settings'), findsNothing);
    // With the overview, its boxes and Save.
    await open({'follows': true, 'overview': true, 'settings': true});
    await tester.tap(find.byKey(const ValueKey('menu-server-settings')));
    await tester.pumpAndSettle();
    expect(find.text('Server name'), findsOneWidget);
    expect(find.text('Save'), findsOneWidget);
  });

  testWidgets('a pin has Jump, and Unpin only where core’s can_pin says', (tester) async {
    tall(tester);
    final g = _Guild()..pins = [pin('Movie at 8', canPin: false)];
    final store = _Store(g)..channel = {'group': 'g', 'kind': 'text', 'name': 'general'};
    await openFresh(tester, (ctx) => showPinned(ctx, store));
    expect(find.text('Pinned Messages'), findsOneWidget);
    expect(find.text('Jump'), findsOneWidget);
    expect(find.byTooltip('Unpin'), findsNothing, reason: 'a timeout holds pins');

    g.pins = [pin('Movie at 8', canPin: true)];
    await openFresh(tester, (ctx) => showPinned(ctx, store));
    expect(find.byTooltip('Unpin'), findsOneWidget);
    await tester.tap(find.byTooltip('Unpin'));
    await tester.pumpAndSettle();
    expect(g.calls.where((c) => c.$1 == 'pin').single.$2['pinned'], false);
  });
}
