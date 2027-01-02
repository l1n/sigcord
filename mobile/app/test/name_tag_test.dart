// Discord's mark on the phone (lib/name_tag.dart): after the name of
// someone a bridge brought, where a webhook's post has APP, and on a channel
// that's bridged, on core's own demo.
import 'dart:async';
import 'dart:io' show File;
import 'dart:typed_data';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/home.dart';
import 'package:signal_guilds/messages.dart' show MessageTile;
import 'package:signal_guilds/name_tag.dart';
import 'package:signal_guilds/native.dart' show Guild, NativeError;
import 'package:signal_guilds/notify.dart' show NativeNotify;
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';

import 'core_demo.dart';

class _Guild extends Fake implements Guild {
  _Guild(this.core);
  final CoreDemo core;
  final _changes = StreamController<Json>.broadcast();

  @override
  Stream<Json> get changes => _changes.stream;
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
  @override
  Future<Uint8List> bytes(String method, [Json params = const {}]) async => core.bytes(method, params);
}

const _discord = ValueKey('mark-discord'), _link = ValueKey('mark-link');

Widget _row(Object? tag, {bool quiet = false, bool app = true}) => MaterialApp(
    theme: buildTheme(),
    home: Scaffold(body: Row(children: [const Flexible(child: Text('Dee')), ...afterName(tag, quiet: quiet, app: app)])));

void main() {
  testWidgets("the demo's #general and Dee have it, and nobody else", (tester) async {
    tester.view.physicalSize = const Size(412, 915);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    // The test font is wider than any phone's.
    tester.platformDispatcher.textScaleFactorTestValue = 0.5;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(NativeNotify.ch, (c) async => null);
    final core = CoreDemo.start();
    final store = GuildStore(_Guild(core), demo: true);
    Future<void> settle() async {
      for (var i = 0; i < 6; i++) {
        await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 5)));
        await tester.pump(const Duration(milliseconds: 300));
      }
    }

    await store.init();
    await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: HomeScreen(store: store)));
    await settle();
    await store.selectServer(core.server, open: core.channel('general'));
    await settle();

    // Each row's own mark, whatever is on screen.
    final tiles = tester.widgetList<MessageTile>(find.byType(MessageTile));
    final dees = [for (final t in tiles) if (t.msg['webhook'] == 'Dee' && !t.grouped) t];
    expect(dees, isNotEmpty);
    for (final t in tiles) {
      final quoted = (t.msg['quote'] as Map?)?['tag'] != null ? 1 : 0;
      final marks = (t.msg['tag'] != null && !t.grouped ? 1 : 0) + quoted;
      expect(find.descendant(of: find.byWidget(t), matching: find.byKey(_discord)), findsNWidgets(marks), reason: '${t.msg['author_name']}');
    }
    expect(find.text('APP'), findsNothing, reason: "she's a person");
    expect(find.descendant(of: find.byType(AppBar), matching: find.byKey(_discord)), findsOneWidget, reason: 'over the chat');

    // The list of channels: #general, and no other.
    await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: Scaffold(body: ChannelList(store: store, onPicked: () {}))));
    await settle();
    expect(find.byKey(_discord), findsOneWidget);
    expect(tester.getCenter(find.byKey(_discord)).dy, moreOrLessEquals(tester.getCenter(find.text('general')).dy, epsilon: 3));
    expect(store.channel!['spoken'], contains('bridged with Discord'));
    await tester.pumpWidget(const SizedBox());
    store.dispose();
    core.stop();
  });

  testWidgets('each mark, and its words', (tester) async {
    await tester.pumpWidget(_row({'mark': 'discord', 'said': 'from Discord', 'tip': 'From Discord', 'ink': 0x5865F2}));
    expect(find.byKey(_discord), findsOneWidget);
    expect(find.byTooltip('From Discord'), findsOneWidget);
    // Anywhere else has a link, never Discord's logo.
    await tester.pumpWidget(_row({'mark': 'link', 'said': 'from Matrix', 'tip': 'From Matrix'}));
    expect(find.byKey(_link), findsOneWidget);
    expect(find.byKey(_discord), findsNothing);
    expect(find.byTooltip('From Matrix'), findsOneWidget);
    const app = {'mark': 'app', 'said': 'app'};
    await tester.pumpWidget(_row(app));
    expect(find.text('APP'), findsOneWidget);
    await tester.pumpWidget(_row(app, app: false));
    expect(find.text('APP'), findsNothing);
    await tester.pumpWidget(_row(null));
    expect(find.byType(NameTag), findsNothing);
  });

  testWidgets('a long name gives way to it', (tester) async {
    await tester.pumpWidget(MaterialApp(
        home: Scaffold(
            body: SizedBox(
                width: 90,
                child: Row(children: [
                  const Flexible(child: Text('a-channel-with-quite-a-name', maxLines: 1, overflow: TextOverflow.ellipsis)),
                  ...afterName({'mark': 'discord', 'tip': 'Bridged with Discord', 'ink': 0x5865F2}, quiet: true),
                ])))));
    expect(tester.takeException(), isNull);
    expect(tester.getRect(find.byKey(_discord)).right, lessThanOrEqualTo(90));
  });

  test("the logo is the desktop's, whole, with holes for the eyes", () {
    expect(File('../../assets/icons/discord.svg').readAsStringSync(), contains(' d="$discordPath"'));
    // Both ears, both feet and the forehead; then the eyes, and what's round it.
    for (final at in const [Offset(7, 4), Offset(17, 4), Offset(0.6, 17), Offset(23.4, 17), Offset(12, 5), Offset(12, 12)]) {
      expect(discordLogo.contains(at), isTrue, reason: '$at');
    }
    for (final at in const [Offset(8, 12.9), Offset(16, 12.9), Offset(-0.1, 17), Offset(24.1, 17), Offset(12, 3.5), Offset(12, 20)]) {
      expect(discordLogo.contains(at), isFalse, reason: '$at');
    }
  });
}
