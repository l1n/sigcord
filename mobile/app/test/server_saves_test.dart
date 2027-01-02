// Saving from a server's menu, on core's demo behind the real home screen.
// Its pages open over the channel list, so what they say once they've saved
// goes over that too; AutoMod's and the rules' close once they're saved and
// not before, so a refused save keeps what was typed. And a template that
// can't be read says why once.
import 'dart:typed_data';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/admin.dart' show EmojiField, showCreateServer;
import 'package:signal_guilds/automod.dart' show showAutomod, showRulesEditor;
import 'package:signal_guilds/home.dart';
import 'package:signal_guilds/native.dart' show Guild, NativeError;
import 'package:signal_guilds/notify.dart' show NativeNotify;
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/templates.dart' show CreateFromTemplateScreen;
import 'package:signal_guilds/theme.dart';
import 'package:signal_guilds/trays.dart';

import 'core_demo.dart';

class _Guild extends Fake implements Guild {
  _Guild(this.core);
  final CoreDemo core;

  /// What's refused, the once, and in which words.
  final refuse = <String, String>{};

  @override
  Stream<Json> get changes => const Stream.empty();
  @override
  Future<dynamic> call(String method, [Json params = const {}]) async {
    if (refuse.remove(method) case final why?) throw NativeError(why, text: why);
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

const _screen = Size(412, 915);
const _why = 'You can’t change this server’s settings any more.';

Future<void> _settle(WidgetTester tester) async {
  for (var i = 0; i < 4; i++) {
    await tester.pump(const Duration(milliseconds: 300));
  }
}

/// [test] with the demo's server open and its channels out.
void _home(String what, Future<void> Function(WidgetTester tester, _Guild guild, GuildStore store, BuildContext context) test) => testWidgets(what, (tester) async {
      Pure.appLockStart(null, os: 'android', sdk: 35, fresh: true);
      final core = CoreDemo.start();
      final guild = _Guild(core);
      final store = GuildStore(guild, demo: true);
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(NativeNotify.ch, (c) async => null);
      tester.view.physicalSize = _screen;
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await store.init();
      await store.selectServer(core.server, openFirst: true);
      await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: HomeScreen(store: store)));
      await _settle(tester);
      final trays = tester.state<TraysState>(find.byType(Trays));
      trays.openDrawer();
      await _settle(tester);
      expect(trays.isDrawerOpen, isTrue);

      await test(tester, guild, store, trays.context);

      await tester.pumpWidget(const SizedBox());
      store.notifier.stop();
      store.dispose();
      await tester.pump(const Duration(minutes: 1));
      core.stop();
    });

/// The notice showing [says] is on the screen, whole.
void _shows(WidgetTester tester, String says) {
  final box = find.ancestor(of: find.text(says), matching: find.byType(SnackBar));
  expect(box, findsOneWidget, reason: says);
  final at = tester.getRect(find.text(says));
  expect(at.left >= 0 && at.right <= _screen.width && at.top >= 0 && at.bottom <= _screen.height, isTrue, reason: '“$says” is at $at');
}

void main() {
  _home('AutoMod refused stays with what was typed; saved, it closes and says so over the channels', (tester, guild, store, context) async {
    final saved = showAutomod(context, store);
    await _settle(tester);
    final page = find.widgetWithText(AppBar, Pure.page('automod'));
    final box = find.widgetWithText(TextField, Pure.serverWords('automod')['blocked'] as String);
    await tester.scrollUntilVisible(box, 300, scrollable: find.byType(Scrollable).last);
    await tester.enterText(box, 'owl pellets\nmice');

    // The second of the three things it saves.
    guild.refuse['set_automod_filters'] = _why;
    await tester.tap(find.text(Pure.button('save')));
    await _settle(tester);
    expect(page, findsOneWidget);
    expect(tester.widget<TextField>(box).controller!.text, 'owl pellets\nmice');
    _shows(tester, _why);

    ScaffoldMessenger.of(context).clearSnackBars();
    await tester.tap(find.text(Pure.button('save')));
    await _settle(tester);
    expect(page, findsNothing);
    await saved;
    final st = await store.serverSettings();
    expect(st['automod_words'], ['owl pellets', 'mice']);
    expect(tester.state<TraysState>(find.byType(Trays)).isDrawerOpen, isTrue);
    _shows(tester, Pure.automodSaved(lists: (st['automod_presets'] as List).length, words: 2, spam: st['automod_spam'] == true, mentionLimit: st['automod_mention_limit'] as int?));
  });

  _home('so do the rules', (tester, guild, store, context) async {
    final saved = showRulesEditor(context, store);
    await _settle(tester);
    final page = find.widgetWithText(AppBar, Pure.page('rules'));
    final first = find.byType(TextField).first;
    await tester.enterText(first, 'Hoot quietly');
    guild.refuse['set_rules'] = _why;
    await tester.tap(find.text(Pure.button('save')));
    await _settle(tester);
    expect(page, findsOneWidget);
    expect(tester.widget<TextField>(first).controller!.text, 'Hoot quietly');
    _shows(tester, _why);

    await tester.tap(find.text(Pure.button('save')));
    await _settle(tester);
    expect(page, findsNothing);
    await saved;
    expect(((await store.serverSettings())['rules'] as List).first, 'Hoot quietly');
  });

  _home('a new server starts with the computer’s icon', (tester, guild, store, context) async {
    final done = showCreateServer(context, store);
    await _settle(tester);
    expect(tester.widget<EmojiField>(find.byType(EmojiField)).controller.text, '✨');
    await tester.tap(find.text(Pure.button('cancel')));
    await _settle(tester);
    await done;
  });

  testWidgets('a template that can’t be read says why once, and can’t be tried', (tester) async {
    tester.view.physicalSize = _screen;
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final core = CoreDemo.start();
    addTearDown(core.stop);
    final guild = _Guild(core);
    final store = GuildStore(guild, demo: true);
    await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: CreateFromTemplateScreen(store: store)));
    final box = find.byType(TextField).first;
    FilledButton create() => tester.widget<FilledButton>(find.byType(FilledButton));
    expect(create().onPressed, isNull, reason: 'nothing to read yet');

    const later = '{"template": 2, "name": "Owls", "everyone_permissions": 3}';
    await tester.enterText(box, later);
    await tester.pump();
    final why = Pure.templatePreview(later)['error'] as String;
    expect(find.text(why), findsOneWidget);
    expect(create().onPressed, isNull);

    // What only trying it tells is under the box, until it's another.
    await tester.enterText(box, '{"template": 1, "name": "Owls", "everyone_permissions": 3}');
    await tester.pump();
    expect(find.text(why), findsNothing);
    guild.refuse['create_server_from_template'] = _why;
    await tester.tap(find.byType(FilledButton));
    await _settle(tester);
    expect(find.text(_why), findsOneWidget);
    await tester.enterText(box, '{"template": 1, "name": "Mice", "everyone_permissions": 3}');
    await tester.pump();
    expect(find.text(_why), findsNothing);
    expect(create().onPressed, isNotNull);
    await tester.pumpWidget(const SizedBox());
  });
}
