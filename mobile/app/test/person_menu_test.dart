// A person's rows (person_menu.dart), drawn from core's (member_actions):
// a long press on a message's name or picture opens their sheet, the rest
// of the message its own, a webhook's name too; Invite to Server lists
// core's servers and invites on a tap. Against a fake core.
import 'dart:async';
import 'dart:io';
import 'dart:ui' as ui;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/dms.dart' show showChatMenu;
import 'package:signal_guilds/messages.dart' show MessageTile;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/profiles.dart' show showProfile;
import 'package:signal_guilds/store.dart';
import 'package:signal_guilds/theme.dart';

import 'person_rows.dart';

class _Guild extends Fake implements Guild {
  final calls = <(String, Map<String, dynamic>)>[];
  final changesOut = StreamController<Map<String, dynamic>>.broadcast();
  @override
  Stream<Map<String, dynamic>> get changes => changesOut.stream;
  @override
  Future<dynamic> callApart(String method, [Map<String, dynamic> params = const {}]) => call(method, params);
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add((method, params));
    final inServer = params['server'] != 'home';
    return switch (method) {
      'member_actions' => withRows({
          'aci': params['member'],
          'introduce': true,
          'buzz': true,
          'share_location': 'Share Location…',
          'invite_to': [
            {'id': 's-moths', 'name': 'Moths', 'icon_emoji': null},
            {'id': 's-rust', 'name': 'Rustaceans', 'icon_emoji': '🦀'},
          ],
          'roles': const <dynamic>[],
          'kick': inServer,
          'labels': {'kick': 'Kick Ada'},
        }, inServer: inServer),
      'profile' => {'name': 'Ada', 'profile_name': '', 'about': '', 'about_emoji': ''},
      'groups_in_common' => {'servers': [], 'groups': [], 'summary': 'No servers or groups in common'},
      'menu_commands' || 'blocked' || 'copy_items' => <dynamic>[],
      'map_buzz' => 'Buzzed Ada',
      'invite' => 'Invited Ada to ${params['server']}.',
      _ => null,
    };
  }
}

class _Store extends GuildStore {
  _Store(_Guild super.g, {String server = 'srv'}) {
    me = 'me';
    serverId = server;
    channel = {'group': 'g', 'kind': 'text', 'name': 'general', 'can_send': true, 'can_react': true};
    tree = {'name': 'Night Owls', 'can': <String, dynamic>{}, 'caps': <String, dynamic>{}};
    if (server != 'home') {
      members = {
        'sections': [
          {
            'title': 'Members',
            'members': [
              {'aci': 'ada', 'name': 'Ada', 'presence': '', 'roles': <dynamic>[], 'sub_line': ''}
            ]
          }
        ],
        'roles': const [],
      };
    }
  }
}

Json _msg({String? webhook}) => {
      'group': 'g',
      'author': 'ada',
      'author_name': 'Ada',
      'author_color': null,
      'is_me': false,
      'webhook': webhook,
      // Four in the morning wherever this runs: the test font is wide, and
      // 12:00 PM doesn't fit beside a name in it.
      'sent_at': DateTime(2025, 12, 15, 4).millisecondsSinceEpoch,
      'body': 'hello there',
      'source': 'hello there',
      'spans': [
        {
          'segment': {'t': 'text', 'text': 'hello there'}
        }
      ],
      'reactions': const <Json>[],
      'attachments': const <Json>[],
      'actions': {'can_reply': true},
      'grouped': false,
    };

void main() {
  void tall(WidgetTester tester) {
    tester.view.physicalSize = const Size(1080, 2400);
    tester.view.devicePixelRatio = 2.5;
    addTearDown(tester.view.reset);
  }

  Future<void> tile(WidgetTester tester, _Store store, Json msg) async {
    await tester.pumpWidget(const SizedBox());
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: ListView(children: [MessageTile(store: store, msg: msg, grouped: false, onEdit: (_) {})]))));
    await tester.pumpAndSettle();
  }

  const invite = ValueKey('invite-to-server');

  testWidgets('a long press on the name or picture opens the person; on the text, the message', (tester) async {
    tall(tester);
    for (final server in ['srv', 'home']) {
      final store = _Store(_Guild(), server: server);
      for (final where in [find.text('Ada'), find.byKey(const ValueKey('author-face'))]) {
        await tile(tester, store, _msg());
        await tester.longPress(where);
        await tester.pumpAndSettle();
        expect(find.byKey(invite), findsOneWidget, reason: server);
        expect(find.text('Introduce to…'), findsOneWidget);
        expect(find.byKey(const ValueKey('block')), findsOneWidget);
        // Outside a server, no moderating.
        expect(find.text('Kick Ada'), server == 'srv' ? findsOneWidget : findsNothing);
        expect(find.text('Reply'), findsNothing);
      }
      await tile(tester, store, _msg());
      await tester.longPress(find.textContaining('hello there', findRichText: true));
      await tester.pumpAndSettle();
      expect(find.text('Reply'), findsOneWidget);
      expect(find.byKey(invite), findsNothing);
    }
  });

  testWidgets('a webhook’s name isn’t a person’s: the message’s sheet', (tester) async {
    tall(tester);
    // The test font is wide: room for the APP tag and the time.
    tester.view.physicalSize = const Size(2160, 2400);
    await tile(tester, _Store(_Guild()), _msg(webhook: 'Weather'));
    await tester.longPress(find.text('Weather'));
    await tester.pumpAndSettle();
    expect(find.text('Reply'), findsOneWidget);
    expect(find.byKey(invite), findsNothing);
  });

  Widget host(void Function(BuildContext) open) => MaterialApp(
        home: Scaffold(body: Builder(builder: (ctx) => Center(child: TextButton(onPressed: () => open(ctx), child: const Text('open'))))),
      );

  testWidgets('Invite to Server: core’s servers, and a tap invites, once', (tester) async {
    tall(tester);
    final g = _Guild();
    final store = _Store(g, server: 'home');
    // From a profile, and from a 1:1 chat's menu.
    for (final open in <void Function(BuildContext)>[
      (ctx) => showProfile(ctx, store, 'ada'),
      (ctx) => showChatMenu(ctx, store, {'group': 'g', 'kind': 'dm', 'name': 'Ada', 'peer': 'ada'}),
    ]) {
      g.calls.clear();
      await tester.pumpWidget(const SizedBox());
      await tester.pumpWidget(host(open));
      await tester.tap(find.text('open'));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(invite));
      await tester.pumpAndSettle();
      expect(find.text('Moths'), findsOneWidget);
      expect(g.calls.where((c) => c.$1 == 'invite'), isEmpty);
      await tester.tap(find.byKey(const ValueKey('invite-to-s-rust')));
      await tester.pumpAndSettle();
      expect(g.calls.where((c) => c.$1 == 'invite').map((c) => c.$2), [
        {'server': 's-rust', 'member': 'ada', 'sync': true}
      ]);
      expect(find.text('Moths'), findsNothing);
      expect(store.notice, 'Invited Ada to s-rust.', reason: 'core’s answer is said');
      store.notice = null;
    }
    // A message request isn't answered yet: neither row.
    await tester.pumpWidget(const SizedBox());
    await tester.pumpWidget(host((ctx) => showChatMenu(ctx, store, {'group': 'g', 'kind': 'dm', 'name': 'Ada', 'peer': 'ada', 'request': true})));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    expect(find.byKey(invite), findsNothing);
  });

  testWidgets('Buzz and Share Location, on their profile and in their chat’s menu', (tester) async {
    tall(tester);
    final g = _Guild();
    final store = _Store(g, server: 'home');
    for (final open in <void Function(BuildContext)>[
      (ctx) => showProfile(ctx, store, 'ada'),
      (ctx) => showChatMenu(ctx, store, {'group': 'g', 'kind': 'dm', 'name': 'Ada', 'peer': 'ada'}),
    ]) {
      g.calls.clear();
      store.notice = null;
      await tester.pumpWidget(const SizedBox());
      await tester.pumpWidget(host(open));
      await tester.tap(find.text('open'));
      await tester.pumpAndSettle();
      expect(find.text('Share Location…'), findsOneWidget);
      await tester.tap(find.text('Buzz'));
      await tester.pumpAndSettle();
      expect(g.calls.where((c) => c.$1 == 'map_buzz').single.$2, {'aci': 'ada'});
      expect(store.notice, 'Buzzed Ada');
    }
  });

  // Pictures in light and dark, to look at:
  // SG_PERSON_SHOTS=<dir> flutter test test/person_menu_test.dart
  final shots = Platform.environment['SG_PERSON_SHOTS'];
  testWidgets('pictures', skip: shots == null, (tester) async {
    final flutter = Platform.environment['FLUTTER_ROOT'] ?? '';
    for (final (family, file) in [('Roboto', 'Roboto-Regular.ttf'), ('Roboto', 'Roboto-Bold.ttf'), ('MaterialIcons', 'MaterialIcons-Regular.otf')]) {
      final bytes = File('$flutter/bin/cache/artifacts/material_fonts/$file').readAsBytesSync();
      await (FontLoader(family)..addFont(Future.value(ByteData.sublistView(bytes)))).load();
    }
    await tester.binding.setSurfaceSize(const Size(400, 760));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    for (final p in [defaultPalette, lightPalette]) {
      Palette.current = p;
      for (final server in ['srv', 'home']) {
        final key = GlobalKey();
        await tester.pumpWidget(const SizedBox());
        await tester.pumpWidget(RepaintBoundary(
            key: key,
            child: MaterialApp(
                debugShowCheckedModeBanner: false,
                theme: buildTheme(),
                home: Scaffold(body: ListView(children: [MessageTile(store: _Store(_Guild(), server: server), msg: _msg(), grouped: false, onEdit: (_) {})])))));
        await tester.pumpAndSettle();
        Future<void> picture(String name) async {
          final boundary = key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
          final image = await tester.runAsync(() => boundary.toImage(pixelRatio: 2));
          final png = await tester.runAsync(() => image!.toByteData(format: ui.ImageByteFormat.png));
          File('$shots/$name-${p.id}.png').writeAsBytesSync(png!.buffer.asUint8List());
        }

        await tester.longPress(find.text('Ada'));
        await tester.pumpAndSettle();
        await picture('person-$server');
        if (server == 'srv') continue;
        await tester.tap(find.byKey(invite));
        await tester.pumpAndSettle();
        await picture('invite-to');
      }
    }
    Palette.current = defaultPalette;
  });
}
