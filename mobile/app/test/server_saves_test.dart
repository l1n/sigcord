// Saving from a server's menu, on core's demo behind the real home screen.
// Its pages open over the channel list, so what they say once they've saved
// goes over that too; AutoMod's and the rules', and the forms of a channel,
// a role and the server itself, close once they're saved and not before, so
// a refused save keeps what was typed (saved.dart). And a template that can't
// be read says why once.
import 'dart:async';
import 'dart:typed_data';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/admin.dart' show EmojiField, showChannelEditor, showCreateServer, showRoleEditor, showServerSettings;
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

  /// What a refusal waits for, the once.
  Completer<void>? slow;

  @override
  Stream<Json> get changes => const Stream.empty();
  @override
  Future<dynamic> call(String method, [Json params = const {}]) async {
    if (refuse.remove(method) case final why?) {
      final wait = slow;
      slow = null;
      await wait?.future;
      throw NativeError(why, text: why);
    }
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

/// A dialog's Save, refused: it's all still there, and why is in the dialog,
/// not under it. Then it's let through, and closes.
Future<void> _refusedThenSaved(WidgetTester tester, _Guild guild, String method, {required String save, required void Function() kept}) async {
  guild.refuse[method] = _why;
  await tester.tap(find.widgetWithText(FilledButton, save));
  await _settle(tester);
  kept();
  final why = find.descendant(of: find.byType(AlertDialog), matching: find.text(_why));
  expect(why, findsOneWidget);
  expect(why.hitTestable(), findsOneWidget, reason: 'scrolled to');
  expect(find.byType(SnackBar), findsNothing);

  await tester.tap(find.widgetWithText(FilledButton, save));
  await _settle(tester);
  expect(find.byType(AlertDialog), findsNothing);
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

  _home('so does a channel, edited or new', (tester, guild, store, context) async {
    Json? channel(String name) => store.allChannels.where((c) => c['name'] == name).firstOrNull;
    final box = find.widgetWithText(TextField, Pure.serverWords('channel')['name'] as String);
    final save = find.widgetWithText(FilledButton, Pure.button('save'));

    final general = channel('general')!;
    unawaited(showChannelEditor(context, store, channel: general));
    await _settle(tester);
    await tester.enterText(box, ' ');
    await tester.pump();
    expect(tester.widget<FilledButton>(save).onPressed, isNull, reason: 'it needs a name');
    await tester.enterText(box, 'owl-watch');
    await tester.pump();
    await _refusedThenSaved(tester, guild, 'edit_channel',
        save: Pure.button('save'), kept: () => expect(tester.widget<TextField>(box).controller!.text, 'owl-watch'));
    await store.reload();
    expect(channel('owl-watch')?['id'], general['id']);

    unawaited(showChannelEditor(context, store));
    await _settle(tester);
    await tester.enterText(box, 'mouse-watch');
    await tester.pump();
    await _refusedThenSaved(tester, guild, 'create_channel',
        save: Pure.serverWords('overview')['create'] as String, kept: () => expect(tester.widget<TextField>(box).controller!.text, 'mouse-watch'));
    await store.reload();
    expect(channel('mouse-watch'), isNotNull);
  });

  _home('so does a role, with its permissions', (tester, guild, store, context) async {
    unawaited(showRoleEditor(context, store));
    await _settle(tester);
    final box = find.widgetWithText(TextField, Pure.serverWords('roles')['name'] as String);
    await tester.enterText(box, 'Owl Watch');
    await tester.pump();
    final chip = find.byWidgetPredicate((w) => w is FilterChip && w.onSelected != null && !w.selected).first;
    final label = tester.widget<Text>(find.descendant(of: chip, matching: find.byType(Text))).data!;
    await tester.ensureVisible(chip);
    await tester.pump();
    await tester.tap(chip);
    await tester.pump();
    FilterChip picked() => tester.widget<FilterChip>(find.widgetWithText(FilterChip, label));
    expect(picked().selected, isTrue);
    await _refusedThenSaved(tester, guild, 'create_role', save: Pure.serverWords('overview')['create'] as String, kept: () {
      expect(tester.widget<TextField>(box).controller!.text, 'Owl Watch');
      expect(picked().selected, isTrue);
    });
    final roles = (await guild.call('members', {'server': store.serverId}) as Map)['roles'] as List;
    expect([for (final r in roles) (r as Map)['name']], contains('Owl Watch'));
  });

  _home('so does the server’s name; left while it saves, a refusal is a notice', (tester, guild, store, context) async {
    final box = find.widgetWithText(TextField, Pure.serverWords('overview')['name'] as String);
    unawaited(showServerSettings(context, store));
    await _settle(tester);
    await tester.enterText(box, '');
    await tester.pump();
    expect(find.text(Pure.serverWords('overview')['needs_name'] as String), findsOneWidget);
    await tester.enterText(box, 'Day Owls');
    await tester.pump();
    await _refusedThenSaved(tester, guild, 'edit_server',
        save: Pure.button('save'), kept: () => expect(tester.widget<TextField>(box).controller!.text, 'Day Owls'));
    expect((await store.serverSettings())['name'], 'Day Owls');

    unawaited(showServerSettings(context, store));
    await _settle(tester);
    await tester.enterText(box, 'Dawn Owls');
    await tester.pump();
    guild.refuse['edit_server'] = _why;
    final answer = guild.slow = Completer<void>();
    await tester.tap(find.widgetWithText(FilledButton, Pure.button('save')));
    await tester.pump();
    await tester.tap(find.text(Pure.button('cancel')));
    await _settle(tester);
    expect(find.byType(AlertDialog), findsNothing);
    answer.complete();
    await _settle(tester);
    _shows(tester, _why);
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
