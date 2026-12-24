// Words core decides and the phone only draws (DESIGN.md, Shared logic):
// search's filters and help (guild_core::search::options), a thread's
// count, list line and dialogs (guild_core::thread_words). Core's tests
// check the words; these check the screens show core's (AutoMod's mention
// limit too: guild_core::automod_mentions), through the host
// library (pure.dart), so the phone and the desktop can't drift apart.
import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/automod.dart';
import 'package:signal_guilds/call_ui.dart' show GroupCallButton;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/search.dart';
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';
import 'package:signal_guilds/threads.dart';

class _Guild extends Fake implements Guild {
  List<Json> threads = [];
  Json settings = {};
  final _changes = StreamController<Json>.broadcast();

  @override
  Stream<Json> get changes => _changes.stream;

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    switch (method) {
      case 'threads':
        return threads;
      case 'server_settings':
        return settings;
      case 'automod_presets':
        return <Json>[];
    }
    return null;
  }
}

Widget _app(Widget home) => MaterialApp(debugShowCheckedModeBanner: false, theme: buildTheme(), home: home);

void main() {
  testWidgets('search: core’s filter chips and help', (tester) async {
    // Wide enough for every chip in the row.
    tester.view.physicalSize = const Size(2400, 1600);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final store = GuildStore(_Guild());
    await tester.pumpWidget(_app(SearchScreen(store: store)));
    await tester.pumpAndSettle();
    final (:options, :filters) = Pure.searchOptions();
    expect(filters, contains('has:poll'));
    for (final f in filters) {
      expect(find.widgetWithText(ActionChip, f), findsOneWidget, reason: f);
    }
    // Each help row: the option, then what follows it.
    for (final o in options) {
      expect(find.text('${o['key']} ${o['example']}'), findsOneWidget, reason: '$o');
    }
  });

  testWidgets('a thread’s chip counts its messages in core’s words', (tester) async {
    final store = GuildStore(_Guild());
    await tester.pumpWidget(_app(Scaffold(
      body: Column(children: [
        ThreadChip(store: store, thread: const {'id': 't1', 'name': 'Plans', 'count': 0}),
        ThreadChip(store: store, thread: const {'id': 't2', 'name': 'Picnic', 'count': 3}),
      ]),
    )));
    expect(find.text(' · No messages yet'), findsOneWidget);
    expect(find.text(' · 3 messages'), findsOneWidget);
  });

  testWidgets('Create Thread: core’s dialog, its suggested name and Discord’s longest', (tester) async {
    final store = GuildStore(_Guild());
    await tester.pumpWidget(_app(Scaffold(
      body: Builder(
        builder: (context) => TextButton(
          onPressed: () => startThread(context, store, const {'group': 'g', 'author': 'a', 'sent_at': 1, 'body': 'Picnic\non Saturday?'}),
          child: const Text('go'),
        ),
      ),
    )));
    await tester.tap(find.text('go'));
    await tester.pumpAndSettle();
    final f = Pure.threadCreateForm('Picnic\non Saturday?');
    expect(f['name'], 'Picnic on Saturday?');
    expect(find.text(f['title'] as String), findsWidgets);
    expect(find.text(f['note'] as String), findsOneWidget);
    final field = tester.widget<TextField>(find.byType(TextField));
    expect(field.controller!.text, 'Picnic on Saturday?');
    expect(field.maxLength, 100);
    expect(find.widgetWithText(FilledButton, f['action'] as String), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
  });

  testWidgets('the threads list: core’s line for each', (tester) async {
    final g = _Guild()
      ..threads = [
        {'id': 't1', 'name': 'Plans', 'count': 2, 'last_at': 0, 'created_by_name': 'Ada'},
        {'id': 't2', 'name': 'Old', 'count': 0, 'created_by_name': 'Bo', 'archived': true},
      ];
    final store = GuildStore(g);
    await tester.pumpWidget(_app(Scaffold(
      body: Builder(
        builder: (context) => TextButton(onPressed: () => showThreads(context, store), child: const Text('go')),
      ),
    )));
    await tester.tap(find.text('go'));
    await tester.pumpAndSettle();
    expect(find.text('2 messages · started by Ada'), findsOneWidget);
    expect(find.text('No messages yet · started by Bo'), findsOneWidget);
  });

  testWidgets('the threads list: core’s title, parts and empty words, as the computer’s', (tester) async {
    final g = _Guild()
      ..threads = [
        {'id': 't1', 'name': 'Plans', 'count': 2, 'last_at': 0, 'created_by_name': 'Ada'},
        {'id': 't2', 'name': 'Old', 'count': 0, 'created_by_name': 'Bo', 'archived': true},
      ];
    final store = GuildStore(g);
    Future<void> open() async {
      await tester.pumpWidget(_app(Scaffold(
        body: Builder(builder: (context) => TextButton(onPressed: () => showThreads(context, store), child: const Text('go'))),
      )));
      await tester.tap(find.text('go'));
      await tester.pumpAndSettle();
    }

    await open();
    expect(find.text('Threads'), findsOneWidget);
    expect(find.text('ACTIVE — 1'), findsOneWidget);
    expect(find.text('ARCHIVED — 1'), findsOneWidget);
    // None: core's words, which name no gesture (both apps open a
    // message's menu their own way).
    g.threads = [];
    await tester.pumpWidget(const SizedBox());
    await open();
    expect(find.text('There are no threads.'), findsOneWidget);
    expect(find.text(Pure.threadWords['empty_body'] as String), findsOneWidget);
    expect(find.textContaining('ACTIVE'), findsNothing);
  });

  testWidgets('a group chat’s call button: core’s words and tip', (tester) async {
    final store = GuildStore(_Guild());
    await tester.pumpWidget(_app(Scaffold(
      appBar: AppBar(actions: [
        GroupCallButton(store: store, ch: const {'group': 'g1', 'name': 'Plans', 'kind': 'group'})
      ]),
    )));
    await tester.pump();
    // Nobody in it: start one, with core's tip.
    expect(find.byTooltip('Start a call in Plans'), findsOneWidget);
    expect(Pure.callButton('group', 'Plans', people: 2)['label'], 'Join Call · 2');
  });

  testWidgets('AutoMod’s mention limit: core’s words and Discord’s range', (tester) async {
    tester.view.physicalSize = const Size(1200, 4000);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final g = _Guild()..settings = {'automod_mention_limit': 12};
    final store = GuildStore(g);
    await tester.pumpWidget(_app(Scaffold(
      body: Builder(builder: (context) => TextButton(onPressed: () => showAutomod(context, store), child: const Text('go'))),
    )));
    await tester.tap(find.text('go'));
    await tester.pumpAndSettle();
    final row = Pure.automodMentionLimit(12);
    expect(find.text(row['title'] as String), findsOneWidget);
    expect(find.text(row['summary'] as String), findsOneWidget);
    final slider = tester.widget<Slider>(find.byType(Slider));
    expect((slider.value, slider.min, slider.max), (12.0, 1.0, 50.0));
    // Off: core's word for it, and no slider.
    await tester.tap(find.byKey(const ValueKey('automod-mentions')));
    await tester.pumpAndSettle();
    expect(find.descendant(of: find.byKey(const ValueKey('automod-mentions')), matching: find.text(Pure.automodMentionLimit(null)['summary'] as String)),
        findsOneWidget);
    expect(find.byType(Slider), findsNothing);
  });

  testWidgets('a rule’s box holds core’s longest rule (Discord’s 300), as the computer’s does', (tester) async {
    final g = _Guild()..settings = {'rules': ['Be kind']};
    final store = GuildStore(g);
    await tester.pumpWidget(_app(Scaffold(
      body: Builder(builder: (context) => TextButton(onPressed: () => showRulesEditor(context, store), child: const Text('go'))),
    )));
    await tester.tap(find.text('go'));
    await tester.pumpAndSettle();
    expect(Pure.limits['rule_chars'], 300);
    final box = tester.widget<TextField>(find.widgetWithText(TextField, 'Be kind'));
    expect(box.maxLength, Pure.limits['rule_chars']);
  });
}
