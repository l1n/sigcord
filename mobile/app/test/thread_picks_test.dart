// The emoji, GIF and sticker panel under a thread's message box
// (threads.dart, composer_panel.dart), the chat's own: what's picked goes in
// the thread, as a reply there where one's being written, and Android's back
// closes the panel before the thread. The session is a fake; what the panel
// offers is core's (the host library, vectors/picker_choices.json).
import 'dart:async';
import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/composer_panel.dart' show ExpressionsButton;
import 'package:signal_guilds/emoji.dart' show PickedEmoji;
import 'package:signal_guilds/expressions.dart' show Expression, ExpressionPanel;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';
import 'package:signal_guilds/threads.dart' show ThreadScreen;

const _thread = {'id': 't1', 'name': 'Owls', 'group': 'g1', 'root_author': 'ada', 'root_sent_at': 1, 'archived': false, 'can_manage': false};

class _Guild extends Fake implements Guild {
  final sent = <(String, Json)>[];
  final _changes = StreamController<Json>.broadcast();
  @override
  Stream<Json> get changes => _changes.stream;
  @override
  Future<dynamic> callApart(String method, [Map<String, dynamic> params = const {}]) => call(method, params);
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    if (method.startsWith('send_') || method.startsWith('start_')) sent.add((method, params));
    return switch (method) {
      'thread_messages' => [
          {
            'group': 'g1',
            'author': 'ada',
            'author_name': 'Ada',
            'is_me': false,
            'sent_at': 1,
            'body': 'the root',
            'source': 'the root',
            'spans': [
              {
                'segment': {'t': 'text', 'text': 'the root'}
              }
            ],
            'reactions': const <Json>[],
            'attachments': const <Json>[],
            'actions': {'can_reply': true},
            'grouped': false,
          }
        ],
      'panel_prefs' => {'choice': 'emoji', 'keyboard': 0.0, 'keyboard_wide': 0.0},
      'messages' || 'follow_targets' || 'threads' || 'sticker_shelf' || 'sticker_sections' || 'saved_gifs' || 'search_gifs' || 'emoji_catalog' => <dynamic>[],
      _ => null,
    };
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final skip = Platform.environment['SG_FFI_HOST_LIB'] != null || File(Pure.hostLibrary).existsSync() ? null : 'no host build of guild-ffi';
  late _Guild guild;
  late GuildStore store;

  Future<void> settle(WidgetTester tester) async {
    for (var i = 0; i < 8; i++) {
      await tester.pump(const Duration(milliseconds: 60));
    }
  }

  // Under a page of its own, so that back has somewhere to go.
  Future<void> open(WidgetTester tester) async {
    tester.view.physicalSize = const Size(1080, 2400);
    tester.view.devicePixelRatio = 2;
    addTearDown(tester.view.reset);
    guild = _Guild();
    store = GuildStore(guild)..serverId = 's';
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: Builder(
        builder: (context) => TextButton(
          onPressed: () => Navigator.of(context).push(MaterialPageRoute<void>(builder: (_) => ThreadScreen(store: store, thread: _thread))),
          child: const Text('the channel'),
        ),
      ),
    ));
    await tester.tap(find.text('the channel'));
    await settle(tester);
    expect(find.byType(ThreadScreen), findsOneWidget);
  }

  Future<ExpressionPanel> panel(WidgetTester tester) async {
    if (find.byType(ExpressionPanel).evaluate().isEmpty) {
      await tester.tap(find.byType(ExpressionsButton));
      await settle(tester);
    }
    return tester.widget<ExpressionPanel>(find.byType(ExpressionPanel));
  }

  testWidgets('an emoji goes in the thread’s box', (tester) async {
    await open(tester);
    final p = await panel(tester);
    expect(p.choices, [Expression.emoji, Expression.gifs, Expression.stickers]);
    p.onEmoji!(const PickedEmoji.unicode('🦉'));
    await tester.pump();
    expect(tester.widget<TextField>(find.byType(TextField).first).controller!.text, '🦉');
    p.onBackspace!();
    await tester.pump();
    expect(tester.widget<TextField>(find.byType(TextField).first).controller!.text, '');
    expect(guild.sent, isEmpty);
    await tester.pumpWidget(const SizedBox());
  }, skip: skip != null);

  testWidgets('a sticker and GIFs go in the thread, the first as the reply', (tester) async {
    await open(tester);
    await tester.longPress(find.textContaining('the root', findRichText: true));
    await settle(tester);
    await tester.tap(find.text('Reply'));
    await settle(tester);
    expect(find.textContaining('Replying to '), findsOneWidget);
    // The keyboard came with the reply; the panel takes its place.
    final p = await panel(tester);
    p.onSticker!({'pack_id': 'p', 'pack_key': 'k', 'sticker_id': 3, 'emoji': '🦉'});
    await settle(tester);
    const at = {'server': 's', 'group': 'g1', 'thread': 't1'};
    expect(guild.sent.single.$1, 'start_sticker');
    expect(guild.sent.single.$2, {...at, 'pack_id': 'p', 'pack_key': 'k', 'sticker_id': 3, 'emoji': '🦉', 'reply_to': {'author': 'ada', 'sent_at': 1}});
    expect(find.textContaining('Replying to '), findsNothing);
    await p.sendGif!(saved: 'owl');
    await p.sendGif!(found: {'id': 'moth'});
    await settle(tester);
    expect(guild.sent[1].$1, 'send_gif');
    expect(guild.sent[1].$2, {...at, 'id': 'owl'});
    expect(guild.sent[2].$1, 'send_found_gif');
    expect(guild.sent[2].$2, {...at, 'gif': {'id': 'moth'}});
    expect(find.byType(ExpressionPanel), findsOneWidget, reason: 'it stays for the next');
    await tester.pumpWidget(const SizedBox());
  }, skip: skip != null);

  testWidgets('back closes the panel, then the thread', (tester) async {
    await open(tester);
    await panel(tester);
    await tester.binding.handlePopRoute();
    await settle(tester);
    expect(find.byType(ExpressionPanel), findsNothing);
    expect(find.byType(ThreadScreen), findsOneWidget);
    await tester.binding.handlePopRoute();
    await settle(tester);
    expect(find.byType(ThreadScreen), findsNothing);
    await tester.pumpWidget(const SizedBox());
  }, skip: skip != null, variant: TargetPlatformVariant.only(TargetPlatform.android));
}
