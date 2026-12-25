// Recent emoji and quick reactions (emoji_use.dart): the picker opens on
// Frequently Used when there's any and has no such tab otherwise, search
// still finds every emoji, the long-press row is the account's quick
// reactions, and Customize reactions saves six different emoji or resets.
// The native library isn't loaded under `flutter test`: the store and its
// core are fakes answering just what these screens ask.
import 'dart:typed_data';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/expressions.dart' show ExpressionPanel;
import 'package:signal_guilds/emoji.dart';
import 'package:signal_guilds/emoji_use.dart';
import 'package:signal_guilds/messages.dart' show MessageTile;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';
import 'package:signal_guilds/video_reactions.dart' show twemojiPng;

Json _cat(String e, String name, String sc, String cat) => {'emoji': e, 'name': name, 'shortcode': sc, 'category': cat, 'files': <String>[]};

final _catalog = [
  _cat('😀', 'grinning face', 'grinning', 'People'),
  _cat('😂', 'face with tears of joy', 'joy', 'People'),
  _cat('🦉', 'owl', 'owl', 'Nature'),
  _cat('🔥', 'fire', 'fire', 'Nature'),
];

class _Guild extends Fake implements Guild {
  _Guild(this.recent);
  final List<Json> recent;
  final log = <String>[];

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    log.add(params.isEmpty ? method : '$method ${params.values.join(' ')}');
    switch (method) {
      case 'recent_emoji':
        return recent;
      case 'quick_reactions':
        return {
          'emoji': ['🔥', '👍', '❤️', '😂', '🙏', '🎉'],
          'source': 'signal'
        };
      case 'call_reactions':
        return ['🔥', '👍', '❤️', '😂', '🙏', '🎉'];
      case 'emoji.search':
        // guild-core ranks (its tests); this stand-in answers in reverse
        // catalog order, so the picker is seen to keep the core's order.
        final q = (params['query'] as String).replaceAll(':', '').trim().toLowerCase();
        return [
          for (final e in _catalog.reversed)
            if ((e['name'] as String).contains(q) || (e['shortcode'] as String).contains(q)) e
        ];
    }
    return null;
  }
}

class _Store extends Fake implements GuildStore {
  _Store({List<Json> recent = const [], this.serverId = 'home'}) : guild = _Guild(recent);
  @override
  final _Guild guild;
  final reacted = <String>[];
  @override
  String? serverId;
  @override
  bool get isHome => serverId == 'home';
  @override
  List<Json> emoji = [];
  @override
  List<Json> servers = const [];
  @override
  Json? channel = {'group': 'g', 'kind': 'dm', 'can_react': true, 'can_send': false};
  @override
  int? actionsFor;
  @override
  DateTime? get timedOutUntil => null;
  @override
  List<Json> get memberList => const [];
  @override
  List<String> get emojiCategories => const ['People', 'Nature'];
  @override
  List<Json> get emojiCatalog => _catalog;
  @override
  List<Json> catalogIn(String category) => _catalog.where((e) => e['category'] == category).toList();
  @override
  Future<void> loadCatalog() async {}
  @override
  List<Json> attachmentsOf(Json msg) => const [];
  @override
  List<Json>? segmentsOf(String text) => null;
  @override
  Future<Uint8List?> avatarOf(String aci) async => null;
  @override
  bool can(String p) => false;
  @override
  Future<void> react(Json msg, Json emoji, bool add, {bool burst = false}) async => reacted.add('${add ? '+' : '-'}${emoji['v']}');
  @override
  void showNotice(String text) {}
}

Json _recent(String e, String sc) => {'t': 'unicode', 'emoji': e, 'files': <String>[], 'shortcode': sc};

/// The picker, opened from a button; what it returns goes in [picked].
Future<void> _picker(WidgetTester tester, _Store store, List<PickedEmoji?> picked, {bool forReaction = false}) async {
  await tester.pumpWidget(MaterialApp(
    theme: buildTheme(),
    home: Builder(
      builder: (context) => Scaffold(
        body: TextButton(onPressed: () async => picked.add(await showEmojiPicker(context, store, forReaction: forReaction)), child: const Text('go')),
      ),
    ),
  ));
  await tester.tap(find.text('go'));
  await tester.pumpAndSettle();
}

/// Customize reactions, opened over a page as the picker's pencil does.
Future<void> _customize(WidgetTester tester, _Store store, List<String> initial, String source) async {
  await tester.pumpWidget(MaterialApp(
    key: UniqueKey(),
    theme: buildTheme(),
    home: Builder(
      builder: (context) => Scaffold(
        body: TextButton(
          onPressed: () => Navigator.of(context).push(MaterialPageRoute<void>(builder: (_) => CustomizeReactions(store: store, initial: initial, source: source))),
          child: const Text('open'),
        ),
      ),
    ),
  ));
  await tester.tap(find.text('open'));
  await tester.pumpAndSettle();
}

Finder _emoji(String e) => find.byWidgetPredicate((w) => w is TwemojiImage && w.text == e);

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  testWidgets('the picker opens on Frequently Used, and a tap picks from it', (tester) async {
    final store = _Store(recent: [_recent('🦉', 'owl'), _recent('🎉', 'tada')]);
    final picked = <PickedEmoji?>[];
    await _picker(tester, store, picked);
    expect(store.guild.log, contains('recent_emoji'));
    expect(find.text('Frequently Used'), findsOneWidget);
    expect(find.byIcon(Icons.schedule_rounded), findsOneWidget);
    expect(_emoji('🎉'), findsOneWidget);
    // It's in its category too, further down the same scroll.
    await tester.tap(_emoji('🦉').first);
    await tester.pumpAndSettle();
    expect(picked.single?.reaction, {'t': 'unicode', 'v': '🦉'});
  });

  testWidgets('it opens on Frequently Used again, wherever it was left', (tester) async {
    final store = _Store(recent: [_recent('🦉', 'owl')]);
    await _picker(tester, store, []);
    await tester.tap(find.byIcon(Icons.eco_outlined));
    await tester.pumpAndSettle();
    expect(find.text('Nature'), findsOneWidget);
    Navigator.of(tester.element(find.byType(ExpressionPanel))).pop();
    await tester.pumpAndSettle();
    await _picker(tester, store, []);
    expect(find.text('Frequently Used'), findsOneWidget);
  });

  testWidgets('nothing used yet: no Frequently Used tab, the categories', (tester) async {
    final store = _Store();
    await _picker(tester, store, []);
    expect(find.text('Frequently Used'), findsNothing);
    expect(find.byIcon(Icons.schedule_rounded), findsNothing);
    expect(find.text('People'), findsOneWidget);
  });

  testWidgets('search still finds every emoji, used or not', (tester) async {
    final store = _Store(recent: [_recent('🦉', 'owl')]);
    await _picker(tester, store, []);
    await tester.enterText(find.byType(TextField), 'fire');
    await tester.pumpAndSettle();
    expect(find.text('Results'), findsOneWidget);
    expect(_emoji('🔥'), findsOneWidget);
    expect(find.text('Frequently Used'), findsNothing);
  });

  testWidgets('search is the core’s: its order, the server only in one, and no match said', (tester) async {
    final store = _Store(serverId: 'owls');
    final picked = <PickedEmoji?>[];
    await _picker(tester, store, picked);
    await tester.enterText(find.byType(TextField), ':o:');
    await tester.pumpAndSettle();
    expect(store.guild.log, contains('emoji.search :o: owls 400'));
    // As the core answered: the owl (picker order would put the joy face first).
    final owl = tester.getTopLeft(_emoji('🦉'));
    final joy = tester.getTopLeft(_emoji('😂'));
    expect(owl.dx < joy.dx || owl.dy < joy.dy, isTrue);
    await tester.enterText(find.byType(TextField), 'zzqx');
    await tester.pumpAndSettle();
    expect(find.text('No emoji match that search.'), findsOneWidget);
    await tester.enterText(find.byType(TextField), 'owl');
    await tester.pumpAndSettle();
    await tester.tap(_emoji('🦉'));
    await tester.pumpAndSettle();
    expect(picked.single?.reaction, {'t': 'unicode', 'v': '🦉'});

    // At home, no server goes with it.
    final home = _Store();
    await _picker(tester, home, []);
    await tester.enterText(find.byType(TextField), 'fire');
    await tester.pumpAndSettle();
    expect(home.guild.log, contains('emoji.search fire 400'));
  });

  testWidgets('the reaction picker has Customize reactions; the composer’s doesn’t', (tester) async {
    final store = _Store();
    await _picker(tester, store, []);
    expect(find.byKey(const ValueKey('customize-reactions')), findsNothing);
    Navigator.of(tester.element(find.byType(ExpressionPanel))).pop();
    await tester.pumpAndSettle();
    await _picker(tester, store, [], forReaction: true);
    await tester.tap(find.byKey(const ValueKey('customize-reactions')));
    await tester.pumpAndSettle();
    expect(find.text('Customize reactions'), findsOneWidget);
    expect(find.textContaining('From your Signal account.'), findsOneWidget);
  });

  testWidgets('the long-press row is the account’s quick reactions', (tester) async {
    final store = _Store();
    // Read from the core on the first ask.
    expect(quickReactionsOf(store).emoji, defaultQuickReactions);
    await tester.pumpAndSettle();
    expect(quickReactionsOf(store).emoji.first, '🔥');
    expect(quickReactionsOf(store).source, 'signal');
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: Scaffold(
        body: ListView(children: [
          MessageTile(store: store, grouped: false, msg: {
            'group': 'g',
            'author': 'ada',
            'author_name': 'Ada',
            'author_color': null,
            'sent_at': DateTime(2026, 12, 18, 10).millisecondsSinceEpoch,
            'spans': [
              {
                'segment': {'t': 'text', 'text': 'hello there'}
              }
            ],
            'reactions': [],
            // Core's: we may react here.
            'actions': {'can_react': true},
          }),
        ]),
      ),
    ));
    await tester.longPress(find.textContaining('hello there', findRichText: true));
    await tester.pumpAndSettle();
    final row = tester.widgetList<EmojiGlyph>(find.byType(EmojiGlyph)).map((g) => g.emoji).toList();
    expect(row.take(6), ['🔥', '👍', '❤️', '😂', '🙏', '🎉']);
    await tester.tap(find.ancestor(of: find.byType(EmojiGlyph).first, matching: find.byType(InkWell)).first);
    await tester.pumpAndSettle();
    expect(store.reacted, ['+🔥']);
  });

  testWidgets('Customize reactions: a slot, its emoji, six different, saved', (tester) async {
    final store = _Store();
    await _customize(tester, store, defaultQuickReactions, 'default');
    expect(find.textContaining("Signal's defaults."), findsOneWidget);
    // The first slot is chosen: 🦉 goes there, and the second is next.
    await tester.tap(find.text('Nature'));
    await tester.pumpAndSettle();
    await tester.tap(_emoji('🦉'));
    await tester.pump();
    // The fourth slot: 😂 is in it already, so picking 🦉 there swaps.
    await tester.tap(find.byKey(const ValueKey('quick-slot-3')));
    await tester.tap(_emoji('🦉'));
    await tester.pump();
    final slots = [for (var i = 0; i < 6; i++) tester.widget<EmojiGlyph>(find.descendant(of: find.byKey(ValueKey('quick-slot-$i')), matching: find.byType(EmojiGlyph))).emoji];
    expect(slots, ['😂', '👍', '👎', '🦉', '😮', '😢']);
    await tester.tap(find.byKey(const ValueKey('quick-save')));
    await tester.pumpAndSettle();
    expect(store.guild.log, contains('set_quick_reactions [😂, 👍, 👎, 🦉, 😮, 😢]'));
    expect(find.byType(CustomizeReactions), findsNothing, reason: 'saved and closed');

    await _customize(tester, store, slots, 'here');
    expect(find.textContaining('Chosen on this phone.'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('quick-reset')));
    await tester.pumpAndSettle();
    expect(store.guild.log, contains('reset_quick_reactions'));
    expect(find.byType(CustomizeReactions), findsNothing);
  });

  test('Signal’s default quick reactions all have their pictures bundled', () async {
    for (final r in defaultQuickReactions) {
      final png = await twemojiPng(r);
      expect(png, isNotNull, reason: r);
    }
  });
}
