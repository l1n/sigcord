// The panel's stickers (expressions.dart; DESIGN.md, The expression panel):
// every pack in one scroll, asked of the core once, recents first; a pack
// never read is asked for by itself and moves nothing above it; the strip
// follows the scroll and jumps; a hold shows one big
// (sticker_hold.dart), sliding shows the others, letting go sends nothing,
// and a quick drag still scrolls; one tap sends; search by
// emoji or name, with a line when nothing matches; the empty state; a
// sticker in the chat at 160, whose tap opens its pack (sticker_pack.dart)
// with it marked and the pack view's buttons; and Manage reordering our
// packs. The store and the session are fakes.
import 'dart:convert';
import 'dart:typed_data';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/expressions.dart';
import 'package:signal_guilds/section_scroll.dart';
import 'package:signal_guilds/messages.dart' show PackImage;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/sticker_pack.dart' show StickerPackSheet, showStickerPack;
import 'package:signal_guilds/sticker_panel.dart';
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';

final _png = base64Decode('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==');

Json _ref(String id) => {'pack_id': id, 'pack_key': 'k$id'};

class _Guild extends Fake implements Guild {
  _Guild({this.empty = false});
  final bool empty;
  final log = <String>[];

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    log.add(switch (method) {
      'sticker_pack' => 'sticker_pack ${params['pack_id']}',
      'search_stickers' => 'search_stickers ${params['query']}',
      'sticker_pack_view' => 'sticker_pack_view ${params['pack_id']} ${params['sticker_id']} ${params['server']}',
      'sticker_pack_act' => 'sticker_pack_act ${params['action']} ${params['pack_id']} ${params['server']}',
      'set_sticker_order' => 'set_sticker_order ${(params['packs'] as List).join(',')}',
      _ => method,
    });
    switch (method) {
      case 'sticker_shelf':
        return [
          {'pack': _ref('srv'), 'title': 'Night Birds', 'source': 'server', 'installed': false, 'cover': 0},
          {'pack': _ref('a'), 'title': 'Bouncy', 'source': 'mine', 'installed': true, 'cover': 0},
          {'pack': _ref('b'), 'title': 'Doodles', 'source': 'mine', 'installed': true, 'cover': 0},
        ];
      case 'sticker_sections':
        if (empty) return [];
        List<Json> of(String id, int n) => [for (var i = 0; i < n; i++) {'pack': _ref(id), 'sticker_id': i, 'emoji': '😀'}];
        Json sec(String id, String title, List<Json>? stickers) => {'key': id, 'kind': 'pack', 'title': title, 'pack': _ref(id), 'cover': 0, 'stickers': stickers};
        return [
          {
            'key': 'recent',
            'kind': 'recent',
            'title': 'Recent',
            'pack': null,
            'cover': null,
            'stickers': [
              {'pack': _ref('a'), 'sticker_id': 3, 'emoji': '😀'},
              {'pack': _ref('b'), 'sticker_id': 1, 'emoji': '❤️'},
            ],
          },
          // Never read on this device.
          sec('srv', 'Night Birds', null),
          // Bouncy has enough to scroll.
          sec('a', 'Bouncy', of('a', 200)),
          sec('b', 'Doodles', of('b', 6)),
        ];
      case 'sticker_pack':
        return {
          'title': params['pack_id'] == 'a' ? 'Bouncy' : 'Other',
          'author': '',
          // Bouncy has enough to scroll.
          'stickers': [for (var i = 0; i < (params['pack_id'] == 'a' ? 200 : 6); i++) {'id': i, 'emoji': '😀'}],
        };
      case 'sticker_pack_view':
        final id = params['pack_id'] as String;
        if (id == 'gone') {
          return {
            'pack': _ref(id),
            'title': 'Sticker pack',
            'stickers': [],
            'cover': 0,
            'installed': false,
            'actions': [],
            'link': 'https://signal.art/addstickers/#pack_id=gone',
            'error': 'Couldn’t load this sticker pack. Check your connection and try again.',
          };
        }
        return {
          'pack': _ref(id),
          'title': 'Doodles',
          'author': 'Grace',
          // 'few' has a row's worth.
          'summary': id == 'few' ? '3 stickers · by Grace' : '120 stickers · by Grace',
          'stickers': [for (var i = 0; i < (id == 'few' ? 3 : 120); i++) {'pack': _ref(id), 'sticker_id': i, 'emoji': i == 60 ? '🦉' : '😀'}],
          if (params['sticker_id'] != null) 'marked': params['sticker_id'],
          'cover': params['sticker_id'] ?? 0,
          'installed': false,
          'in_server': false,
          'actions': [
            {'action': 'install', 'label': 'Add to my stickers', 'primary': true},
            {'action': 'add_to_server', 'label': 'Add to Night Owls', 'primary': false},
          ],
          'link': 'https://signal.art/addstickers/#pack_id=$id',
        };
      case 'sticker_pack_act':
        // As the network takes a moment.
        await Future<void>.delayed(const Duration(milliseconds: 60));
        log.add('acted');
        return params['action'] == 'install' ? 'Added Doodles to your stickers.' : 'Added Doodles to Night Owls.';
      case 'search_stickers':
        return params['query'] == 'heart'
            ? [
                {'pack': _ref('b'), 'sticker_id': 1, 'emoji': '❤️'}
              ]
            : [];
      case 'installed_sticker_packs':
        return [
          {'pack': _ref('a'), 'title': 'Bouncy'}
        ];
      case 'manifest':
        return {'sticker_packs': []};
    }
    return null;
  }
}

class _Store extends Fake implements GuildStore {
  _Store({bool empty = false}) : guild = _Guild(empty: empty);
  @override
  final _Guild guild;
  final images = <String>[];
  final sent = <Json>[];
  final notices = <String>[];
  @override
  String? serverId = 's1';
  @override
  bool get isHome => false;
  @override
  List<Json> emoji = [];
  @override
  List<Json> servers = [
    {'id': 's1', 'name': 'Night Owls'}
  ];
  @override
  Json? tree = {'name': 'Night Owls'};
  @override
  List<String> get emojiCategories => const [];
  @override
  List<Json> get emojiCatalog => const [];
  @override
  List<Json> catalogIn(String category) => const [];
  @override
  bool can(String p) => true;
  @override
  Future<Uint8List?> image(String packId, String packKey, int stickerId) async {
    images.add('$packId:$stickerId');
    return _png;
  }

  @override
  Future<Json?> stickerPack(String packId, String packKey) async => await guild.call('sticker_pack', {'pack_id': packId}) as Json;
  @override
  Future<void> sendSticker(Json seg) async => sent.add(seg);
  @override
  Future<void> run(Future<dynamic> Function() f) async => f();
  @override
  void showNotice(String text) => notices.add(text);
  @override
  List<Json>? segmentsOf(String text) => [
        {'t': 'text', 'text': text}
      ];
}

Future<void> _settle(WidgetTester tester) async {
  for (var i = 0; i < 6; i++) {
    await tester.pump(const Duration(milliseconds: 50));
  }
}

Future<void> _panel(WidgetTester tester, _Store store, {String query = '', void Function(Json)? onSend}) async {
  await tester.pumpWidget(MaterialApp(
    theme: buildTheme(),
    home: Scaffold(body: Material(child: StickerChoice(store: store, query: query, onPick: onSend ?? (_) {}))),
  ));
  await _settle(tester);
}

void main() {
  // In Bouncy, one of its own (Recents may show the same one).
  Finder inBouncy(int id) => find.byKey(ValueKey('sticker a $id')).last;
  ScrollPosition at(WidgetTester tester) =>
      tester.state<ScrollableState>(find.descendant(of: find.byKey(const ValueKey('section-scroll')), matching: find.byType(Scrollable))).position;
  String? current(WidgetTester tester) => tester.state<SectionScrollState>(find.byType(SectionScroll)).current.value;

  testWidgets('one scroll of every pack; one never read fills its own place', (tester) async {
    final store = _Store();
    store.serverId = 'one';
    await _panel(tester, store);
    expect(store.guild.log.where((l) => l == 'sticker_sections').length, 1);
    // Only the one not read yet is asked for.
    expect(store.guild.log.where((l) => l.startsWith('sticker_pack')).toList(), ['sticker_pack srv']);
    for (final title in ['Recent', 'Night Birds', 'Bouncy']) {
      expect(find.text(title), findsOneWidget);
    }
    expect(find.byKey(const ValueKey('sticker srv 0')), findsOneWidget);
    // Four or more across, whatever the pack.
    final row = tester.getTopLeft(inBouncy(0)).dy;
    expect(tester.getTopLeft(inBouncy(4)).dy, row);
    // Only what's near the screen is built and fetched, not all 200.
    expect(store.images.where((i) => i.startsWith('a:')).length, lessThan(150));
  });

  testWidgets('the strip jumps, and follows the scroll', (tester) async {
    final store = _Store();
    await _panel(tester, store);
    expect(current(tester), 'recent');
    await tester.tap(find.byKey(const ValueKey('strip b')));
    await _settle(tester);
    expect(find.text('Doodles'), findsOneWidget);
    expect(find.byKey(const ValueKey('sticker b 5')), findsOneWidget);
    expect(current(tester), 'b', reason: 'the last pack, though the scroll ends before its title reaches the top');
    await tester.tap(find.byKey(const ValueKey('strip a')));
    await _settle(tester);
    expect(current(tester), 'a');
    expect(tester.getTopLeft(find.text('Bouncy')).dy, lessThan(SectionScroll.stripHeight + 20), reason: 'at the top');
    at(tester).jumpTo(0);
    await tester.drag(find.byKey(const ValueKey('section-scroll')), const Offset(0, 30));
    await _settle(tester);
    expect(current(tester), 'recent');
  });

  testWidgets('a pack’s list arriving above what’s shown moves nothing', (tester) async {
    Widget scroll(List<ScrollSection> s) => MaterialApp(home: Scaffold(body: SectionScroll(sections: s, target: 80, least: 4)));
    ScrollSection sec(String k, int n, {SectionState state = SectionState.ready}) =>
        ScrollSection(key: k, title: k, icon: Text(k), count: n, state: state, cell: (_, i) => Text('$k$i'));
    await tester.pumpWidget(scroll([sec('x', 0, state: SectionState.loading), sec('y', 300)]));
    at(tester).jumpTo(900);
    await tester.pump();
    final y = find.textContaining(RegExp(r'^y\d+$')).evaluate().map((e) => (e.widget as Text).data!).toList();
    final mid = find.text(y[y.length ~/ 2]);
    final was = tester.getTopLeft(mid);
    await tester.pumpWidget(scroll([sec('x', 90), sec('y', 300)]));
    await tester.pump();
    expect((tester.getTopLeft(mid) - was).distance, lessThan(0.01));
    expect(at(tester).pixels, greaterThan(900));
  });

  testWidgets('it opens where it was left, though a section came above', (tester) async {
    SectionScroll.forgetPlaces();
    ScrollSection sec(String k, int n) => ScrollSection(key: k, title: k, icon: Text(k), count: n, cell: (_, i) => Text('$k$i'));
    Future<void> show(List<ScrollSection> s) async {
      await tester.pumpWidget(MaterialApp(home: Scaffold(body: SectionScroll(key: UniqueKey(), sections: s, target: 80, least: 4, place: 'p'))));
      await tester.pump();
    }

    await show([sec('x', 40), sec('y', 300)]);
    // At the top it stays at the top.
    await show([sec('recent', 2), sec('x', 40), sec('y', 300)]);
    expect(at(tester).pixels, 0);
    at(tester).jumpTo(1200);
    await tester.pump();
    final was = tester.getTopLeft(find.text('y100'));
    await show([sec('new', 20), sec('recent', 2), sec('x', 40), sec('y', 300)]);
    expect((tester.getTopLeft(find.text('y100')) - was).distance, lessThan(0.01));
    SectionScroll.forgetPlaces();
  });

  testWidgets('a hold shows it big until let go; a tap sends it', (tester) async {
    final store = _Store();
    final sent = <Json>[];
    await _panel(tester, store, onSend: sent.add);
    final cell = find.byKey(const ValueKey('sticker a 3')).first;
    final hold = await tester.startGesture(tester.getCenter(cell));
    await tester.pump(const Duration(milliseconds: 600));
    final big = find.byKey(const ValueKey('lightbox a 3'));
    expect(big, findsOneWidget);
    expect(tester.getSize(big).width, greaterThan(chatStickerSize), reason: 'bigger than in the chat');
    expect(find.descendant(of: find.byKey(const ValueKey('sticker-lightbox')), matching: find.text('Bouncy')), findsOneWidget, reason: 'its pack');
    await hold.up();
    await tester.pump();
    expect(find.byKey(const ValueKey('sticker-lightbox')), findsNothing);
    expect(sent, isEmpty, reason: 'a preview sends nothing');
    await tester.tap(cell);
    await tester.pump();
    expect(sent.single, {'pack_id': 'a', 'pack_key': 'ka', 'sticker_id': 3, 'fallback': '😀'});
  });

  testWidgets('holding, a slide shows each sticker in turn; letting go sends nothing', (tester) async {
    final store = _Store();
    final sent = <Json>[];
    await _panel(tester, store, onSend: sent.add);
    final hold = await tester.startGesture(tester.getCenter(find.byKey(const ValueKey('sticker a 3')).first));
    await tester.pump(const Duration(milliseconds: 600));
    expect(find.byKey(const ValueKey('lightbox a 3')), findsOneWidget);
    // Under the lightbox now, but found all the same.
    await hold.moveTo(tester.getCenter(find.byKey(const ValueKey('sticker b 1')).first));
    await tester.pump();
    expect(find.byKey(const ValueKey('lightbox a 3')), findsNothing);
    expect(find.byKey(const ValueKey('lightbox b 1')), findsOneWidget);
    expect(find.descendant(of: find.byKey(const ValueKey('sticker-lightbox')), matching: find.text('Doodles')), findsOneWidget);
    // Back again, then off the grid's cells: the last one stays.
    await hold.moveTo(tester.getCenter(find.byKey(const ValueKey('sticker a 3')).first));
    await tester.pump();
    expect(find.byKey(const ValueKey('lightbox a 3')), findsOneWidget);
    await hold.moveTo(tester.getCenter(find.text('Recent')));
    await tester.pump();
    expect(find.byKey(const ValueKey('lightbox a 3')), findsOneWidget);
    await hold.up();
    await _settle(tester);
    expect(find.byKey(const ValueKey('sticker-lightbox')), findsNothing);
    expect(sent, isEmpty, reason: 'letting go sends nothing');
  });

  testWidgets('a quick drag still scrolls; a hold, then a drag, previews and doesn’t', (tester) async {
    final store = _Store();
    final sent = <Json>[];
    await _panel(tester, store, onSend: sent.add);
    double y() => at(tester).pixels;
    await tester.drag(inBouncy(12), const Offset(0, -240));
    await _settle(tester);
    expect(y(), greaterThan(100), reason: 'the drag scrolled');
    expect(find.byKey(const ValueKey('sticker-lightbox')), findsNothing);
    expect(sent, isEmpty);
    // Held first: the same drag moves the preview, not the grid.
    final before = y();
    final hold = await tester.startGesture(tester.getCenter(inBouncy(25)));
    await tester.pump(const Duration(milliseconds: 600));
    expect(find.byKey(const ValueKey('lightbox a 25')), findsOneWidget);
    await hold.moveTo(tester.getCenter(inBouncy(35)));
    await tester.pump();
    expect(y(), before, reason: 'a hold doesn’t scroll');
    expect(find.byKey(const ValueKey('lightbox a 35')), findsOneWidget, reason: 'the sticker under the finger shows');
    await hold.up();
    await _settle(tester);
    expect(find.byKey(const ValueKey('sticker-lightbox')), findsNothing);
    expect(sent, isEmpty);
  });

  testWidgets('choose one, tell me which: the sheet gives back a sticker or an emoji', (tester) async {
    final store = _Store();
    PickedExpression? got;
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: Builder(builder: (context) => Scaffold(body: TextButton(onPressed: () async => got = await pickExpression(context, store), child: const Text('go')))),
    ));
    await tester.tap(find.text('go'));
    await tester.pumpAndSettle();
    // Stickers first, then Emoji; GIFs only go to a chat.
    expect(find.byKey(const ValueKey('expression-stickers')), findsOneWidget);
    expect(find.byKey(const ValueKey('expression-gifs')), findsNothing);
    await tester.tap(find.byKey(const ValueKey('sticker b 1')).first);
    await tester.pumpAndSettle();
    expect(got?.sticker, {'pack_id': 'b', 'pack_key': 'kb', 'sticker_id': 1, 'fallback': '❤️'});
    expect(store.sent, isEmpty, reason: 'told, not sent');
    expect(find.byType(ExpressionPanel), findsNothing);
  });

  testWidgets('search by emoji or name, and a line when nothing matches', (tester) async {
    final store = _Store();
    await _panel(tester, store, query: 'heart');
    await tester.pump(const Duration(milliseconds: 200));
    await _settle(tester);
    expect(store.guild.log, contains('search_stickers heart'));
    expect(find.byKey(const ValueKey('sticker b 1')), findsOneWidget);
    await _panel(tester, store, query: 'zzz');
    await tester.pump(const Duration(milliseconds: 200));
    await _settle(tester);
    expect(find.textContaining('No stickers match that'), findsOneWidget);
  });

  testWidgets('no packs: where they come from, and a way to add one', (tester) async {
    final store = _Store(empty: true);
    store.serverId = 'empty';
    await _panel(tester, store);
    expect(find.text('No stickers yet'), findsOneWidget);
    expect(find.text('Add a pack'), findsOneWidget);
  });

  Future<void> chatSticker(WidgetTester tester, _Store store, Json sticker) async {
    await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: Scaffold(body: Center(child: ChatSticker(store: store, sticker: sticker)))));
    await _settle(tester);
  }

  BoxDecoration? box(WidgetTester tester, int id) => tester.widget<Container>(find.byKey(ValueKey('pack sticker $id'))).decoration as BoxDecoration?;

  testWidgets('in the chat: 160, and a tap opens its pack with it marked', (tester) async {
    final store = _Store();
    await chatSticker(tester, store, {'pack': _ref('b'), 'sticker_id': 60, 'emoji': '🦉'});
    expect(tester.getSize(find.byType(PackImage)), const Size(chatStickerSize, chatStickerSize));
    await tester.tap(find.byKey(const ValueKey('sticker')));
    await _settle(tester);
    await tester.pump(const Duration(milliseconds: 400));
    // Asked of core once, for this pack, this sticker and this server.
    expect(store.guild.log.where((l) => l.startsWith('sticker_pack_view')).toList(), ['sticker_pack_view b 60 s1']);
    expect(find.byType(StickerPackSheet), findsOneWidget);
    expect(find.text('Doodles'), findsOneWidget);
    expect(find.text('120 stickers · by Grace'), findsOneWidget);
    // The one tapped is marked, and scrolled to (it's far down the pack).
    expect(find.byKey(const ValueKey('pack sticker 60')), findsOneWidget);
    expect(box(tester, 60)?.border, isNotNull);
    expect(find.byKey(const ValueKey('pack sticker 0')), findsNothing, reason: 'scrolled past the first rows');
    // Each of the view's buttons, in its words, and the link.
    expect(find.text('Add to my stickers'), findsOneWidget);
    expect(find.text('Add to Night Owls'), findsOneWidget);
    expect(find.text('Copy link'), findsOneWidget);
    await tester.tap(find.text('Add to my stickers'));
    await _settle(tester);
    await tester.pump(const Duration(milliseconds: 400));
    expect(store.guild.log, contains('sticker_pack_act install b s1'));
    expect(store.notices, ['Added Doodles to your stickers.']);
    expect(find.byType(StickerPackSheet), findsNothing, reason: 'done, it closes');
  });

  testWidgets('in the pack, a hold shows a sticker big too', (tester) async {
    final store = _Store();
    await chatSticker(tester, store, {'pack': _ref('b'), 'sticker_id': 1, 'emoji': '😀'});
    await tester.tap(find.byKey(const ValueKey('sticker')));
    await _settle(tester);
    await tester.pump(const Duration(milliseconds: 400));
    expect(box(tester, 1)?.border, isNotNull);
    expect(box(tester, 2), isNull);
    final hold = await tester.startGesture(tester.getCenter(find.byKey(const ValueKey('pack sticker 2'))));
    await tester.pump(const Duration(milliseconds: 600));
    expect(find.byKey(const ValueKey('lightbox b 2')), findsOneWidget);
    await hold.moveTo(tester.getCenter(find.byKey(const ValueKey('pack sticker 3'))));
    await tester.pump();
    expect(find.byKey(const ValueKey('lightbox b 3')), findsOneWidget);
    await hold.up();
    await _settle(tester);
    expect(find.byKey(const ValueKey('sticker-lightbox')), findsNothing);
    expect(find.byType(StickerPackSheet), findsOneWidget, reason: 'still open');
    expect(store.guild.log.where((l) => l.startsWith('sticker_pack_act')), isEmpty);
  });

  testWidgets('a pack of a few stickers makes a short sheet', (tester) async {
    final store = _Store();
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: Scaffold(body: Builder(builder: (c) => TextButton(onPressed: () => showStickerPack(c, store, _ref('few')), child: const Text('open')))),
    ));
    await tester.tap(find.text('open'));
    await _settle(tester);
    expect(find.text('3 stickers · by Grace'), findsOneWidget);
    final screen = tester.getSize(find.byType(Scaffold)).height;
    expect(tester.getSize(find.byKey(const ValueKey('sticker-pack'))).height, lessThan(screen * 0.6), reason: 'a row of stickers and the buttons, no empty space (it may grow to 0.85)');
    expect(find.text('Add to my stickers'), findsOneWidget);
    // Held, it's big over the whole sheet, not squeezed into the row.
    final hold = await tester.startGesture(tester.getCenter(find.byKey(const ValueKey('pack sticker 1'))));
    await tester.pump(const Duration(milliseconds: 600));
    expect(tester.getSize(find.byKey(const ValueKey('lightbox few 1'))).height, greaterThan(180));
    await hold.up();
    await _settle(tester);
    expect(find.byKey(const ValueKey('sticker-lightbox')), findsNothing);
  });

  testWidgets('a pack that can’t be read says why, and Try again asks again', (tester) async {
    final store = _Store();
    await chatSticker(tester, store, {'pack': _ref('gone'), 'sticker_id': 0, 'emoji': '😀'});
    await tester.tap(find.byKey(const ValueKey('sticker')));
    await _settle(tester);
    await tester.pump(const Duration(milliseconds: 400));
    expect(find.textContaining('Couldn’t load this sticker pack'), findsOneWidget);
    expect(find.text('Add to my stickers'), findsNothing);
    await tester.tap(find.text('Try again'));
    await _settle(tester);
    expect(store.guild.log.where((l) => l.startsWith('sticker_pack_view gone')).length, 2);
  });

  testWidgets('Manage: our packs move, as an order the core keeps', (tester) async {
    final store = _Store();
    await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: StickerManagePage(store: store)));
    await _settle(tester);
    expect(find.text('YOURS, IN EVERY CHAT'), findsOneWidget);
    await tester.tap(find.descendant(of: find.byKey(const ValueKey('manage b')), matching: find.byTooltip('Move up')));
    await _settle(tester);
    expect(store.guild.log, contains('set_sticker_order b,a'));
  });

  testWidgets('Manage: a pack link opens the pack, and the list knows once it’s added', (tester) async {
    final store = _Store();
    await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: StickerManagePage(store: store)));
    await _settle(tester);
    final id = 'ab' * 16;
    await tester.enterText(find.byType(TextField), 'https://signal.art/addstickers/#pack_id=$id&pack_key=${'cd' * 32}');
    await tester.tap(find.text('Open'));
    await _settle(tester);
    expect(store.guild.log, contains('sticker_pack_view $id null s1'), reason: 'nothing marked');
    expect(find.byType(StickerPackSheet), findsOneWidget);
    expect(find.text('120 stickers · by Grace'), findsOneWidget);
    expect(store.guild.log.where((l) => l.startsWith('sticker_pack_act')), isEmpty, reason: 'opening adds nothing');
    await tester.tap(find.text('Add to my stickers'));
    await _settle(tester);
    final log = store.guild.log;
    expect(log, contains('sticker_pack_act install $id s1'));
    expect(log.lastIndexOf('sticker_shelf'), greaterThan(log.indexOf('acted')), reason: 'Manage asks again once the Add is done');
    expect(store.notices, ['Added Doodles to your stickers.']);
  });
}
