// Stickers on the friend map (map_stickers.dart) against a fake core: put
// one up at a spot or by a friend's pin, drag it, size it, take it down;
// hide a friend's.
import 'dart:async';
import 'dart:io';
import 'dart:ui' as ui;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/enter_key.dart';
import 'package:signal_guilds/friend_map.dart';
import 'package:signal_guilds/map_stickers.dart';
import 'package:signal_guilds/people_picker.dart';
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/theme.dart';

Map<String, dynamic> sticker(int id, String emoji, {String? from, double? lat, double? lon, double dx = 0, double dy = 0, bool movable = false, required String title}) => {
      'id': id,
      'mine': from == null,
      'from': from,
      'title': title,
      'detail': '${movable ? 'At this spot' : 'By your pin'} · gone in 23 h',
      'lat': lat,
      'lon': lon,
      'dx': dx,
      'dy': dy,
      'px': 56.0,
      'movable': movable,
      'hint': movable ? 'Drag it to move it.' : null,
      'remove': from == null ? 'Take down' : 'Hide',
      'pack_label': 'See its pack',
      'emoji': emoji,
      'files': Pure.twemojiFiles(emoji),
      'sticker': null,
      'sizes': [
        if (from == null)
          for (final (l, z) in [('Small', 60), ('Medium', 100), ('Large', 160)]) {'label': l, 'size': z, 'chosen': z == 100},
      ],
    };

Map<String, dynamic> art(String emoji) => {'emoji': emoji, 'files': Pure.twemojiFiles(emoji)};

class FakeMap implements MapSource {
  final calls = <(String, Map<String, dynamic>)>[];
  var friends = <Map<String, dynamic>>[
    {'aci': 'ada', 'name': 'Ada'},
    {'aci': 'bo', 'name': 'Bo'},
  ];
  late var stickers = [
    sticker(7, '🥐', lat: 37.8000, lon: -122.4500, movable: true, title: 'For Ada and Bo'),
    sticker(9, '🎉', from: 'ada', lat: 37.80195, lon: -122.4477, dx: 40, dy: -34, title: 'From Ada'),
  ];

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add((method, params));
    switch (method) {
      case 'map_view':
        return {
          'view': <String, dynamic>{
            'enabled': true,
            'source': true,
            'capture': 'background',
            'me': <String, dynamic>{'lat': 37.80195, 'lon': -122.4477, 'acc': 8, 'at': 0},
            'friends': [
              <String, dynamic>{'aci': 'ada', 'name': 'Ada', 'mode': 'precise', 'lat': 37.8040, 'lon': -122.4500, 'acc': 6, 'battery': 81, 'facts': [], 'look': {'near': '300 m away', 'line': '300 m away'}},
            ],
            'shares': [],
            'watchers': [],
            'trip': null,
            'places': [],
            'stickers': stickers,
            'sticker_words': <String, dynamic>{'section': 'Stickers', 'here': 'Put a sticker here', 'friend': 'Sticker'},
            'sticker_friends': friends,
            'footprint': <String, dynamic>{},
          },
        };
      case 'map_tick':
        final ticked = params['ticked'] as List;
        return [for (final f in friends) if ((f['name'] as String).toLowerCase().contains((params['query'] as String).toLowerCase()) || ticked.contains(f['aci'])) f];
      case 'map_look':
        return {'land': 0, 'palettes': []};
      case 'map_move_sticker':
        stickers = [for (final s in stickers) s['id'] == params['id'] ? {...s, 'lat': params['lat'], 'lon': params['lon']} : s];
    }
    return null;
  }

  @override
  Future<Uint8List?> tile(int z, int x, int y) async => null;
  @override
  Stream<Map<String, dynamic>> get events => const Stream.empty();
  @override
  Future<Uint8List?> avatar(String aci) async => null;
  @override
  bool get demo => true;
  @override
  late final enterKey = EnterKey((_, [__ = const {}]) async => false, () {});
  /// What's picked next, in turn.
  final picks = <Map<String, dynamic>>[];
  @override
  Future<Map<String, dynamic>?> pickArt(BuildContext context) async => picks.isEmpty ? null : picks.removeAt(0);

  Map<String, dynamic>? last(String method) => calls.where((c) => c.$1 == method).lastOrNull?.$2;
}

Future<FakeMap> pump(WidgetTester tester, {FakeMap? src}) async {
  tester.view.physicalSize = const Size(1080, 2200);
  tester.view.devicePixelRatio = 2.5;
  addTearDown(tester.view.reset);
  final s = src ?? FakeMap();
  await tester.pumpWidget(MaterialApp(theme: buildTheme(Palette.current), home: RepaintBoundary(key: const ValueKey('shot'), child: FriendMapScreen(source: s))));
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 100));
  return s;
}

Future<void> done(WidgetTester tester) async {
  await tester.pumpWidget(const SizedBox());
  await tester.pump(const Duration(seconds: 7));
}

final ours = find.byKey(const ValueKey('map-sticker-me-7'));
final adas = find.byKey(const ValueKey('map-sticker-ada-9'));

void main() {
  testWidgets('at a spot: the art, for whom, and what they’ll see', (tester) async {
    final src = await pump(tester);
    await tester.longPressAt(const Offset(120, 500));
    await tester.pumpAndSettle();
    // Put away without picking: nothing more is asked.
    await tester.tap(find.text('Put a sticker here'));
    await tester.pumpAndSettle();
    expect(find.byType(PutStickerSheet), findsNothing);
    await tester.longPressAt(const Offset(120, 500));
    await tester.pumpAndSettle();
    src.picks.add(art('🎉'));
    await tester.tap(find.text('Put a sticker here'));
    await tester.pumpAndSettle();
    // Core's words, which say the spot is seen and our location isn't sent.
    final e = Pure.mapStickerEditor(null);
    expect(e['note'], contains('Your own location isn\'t sent'));
    expect(find.text(e['note'] as String), findsOneWidget);
    final go = find.widgetWithText(FilledButton, e['action'] as String);
    expect(tester.widget<FilledButton>(go).onPressed, isNull);
    // Another one, if it isn't right.
    src.picks.add(art('🦉'));
    await tester.tap(find.byKey(const ValueKey('map-art')));
    await tester.pump();
    expect(tester.widget<FilledButton>(go).onPressed, isNull, reason: 'for nobody yet');
    // The app's people picker: a search leaves who's ticked in the list.
    await tester.tap(find.widgetWithText(PersonTile, 'Bo'));
    await tester.pump();
    await tester.enterText(find.byKey(const ValueKey('people-search')), 'zz');
    await tester.pumpAndSettle(const Duration(milliseconds: 200));
    expect(find.widgetWithText(PersonTile, 'Bo'), findsOneWidget);
    expect(find.widgetWithText(PersonTile, 'Ada'), findsNothing);
    expect(src.last('map_tick'), {'for': 'sticker', 'query': 'zz', 'ticked': ['bo']});
    await tester.ensureVisible(go);
    await tester.tap(go);
    await tester.pumpAndSettle();
    final sent = src.last('map_place_sticker')!;
    expect(sent['art'], {'emoji': '🦉'});
    expect(sent['to'], ['bo']);
    expect((sent['at'] as Map)['spot'], hasLength(2));
    await done(tester);
  });

  testWidgets('by a friend’s pin: from their card, for them alone', (tester) async {
    final src = await pump(tester);
    await tester.tap(find.byKey(const ValueKey('map-pin-ada')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('map-card-more')));
    await tester.pumpAndSettle();
    src.picks.add(art('🎉'));
    await tester.tap(find.text('Sticker'));
    await tester.pumpAndSettle();
    expect(find.text(Pure.mapStickerEditor('Ada')['title'] as String), findsOneWidget);
    expect(find.byType(PersonTile), findsNothing);
    await tester.tap(find.byType(FilledButton).last);
    await tester.pumpAndSettle();
    expect(src.last('map_place_sticker'), {
      'at': {'friend': 'ada'},
      'art': {'emoji': '🎉'},
      'to': <String>[],
    });
    await done(tester);
  });

  testWidgets('nobody on the map: it says so, and offers nothing', (tester) async {
    final src = FakeMap()..friends = [];
    await pump(tester, src: src);
    await tester.longPressAt(const Offset(120, 500));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Put a sticker here'));
    await tester.pumpAndSettle();
    expect(find.text(Pure.mapStickerEditor(null)['nobody'] as String), findsOneWidget);
    expect(find.descendant(of: find.byType(PutStickerSheet), matching: find.byType(FilledButton)), findsNothing);
    await done(tester);
  });

  testWidgets('ours: dragged, sized, taken down', (tester) async {
    final src = await pump(tester);
    final was = tester.getCenter(ours);
    // Past the drag's slop first, so the rest is all movement.
    final g = await tester.startGesture(was);
    await g.moveBy(const Offset(0, -30));
    await g.moveBy(const Offset(50, -50));
    await tester.pump();
    final held = tester.getCenter(ours);
    expect(held.dx, greaterThan(was.dx + 40));
    await g.up();
    await tester.pumpAndSettle();
    final moved = src.last('map_move_sticker')!;
    expect(moved['id'], 7);
    expect(moved['lat'], greaterThan(37.8000));
    expect(moved['lon'], greaterThan(-122.4500));
    expect((tester.getCenter(ours) - held).distance, lessThan(1), reason: 'it stays where it was let go');

    await tester.tap(ours);
    await tester.pump();
    expect(find.text('For Ada and Bo'), findsOneWidget);
    await tester.tap(find.text('Large'));
    await tester.pump();
    expect(src.last('map_size_sticker'), {'id': 7, 'size': 160});
    await tester.tap(find.text('Take down'));
    await tester.pump();
    expect(src.last('map_remove_sticker'), {'id': 7});
    expect(find.text('For Ada and Bo'), findsNothing);
    await done(tester);
  });

  testWidgets('a friend’s: by our pin, not ours to move or size, hidden here', (tester) async {
    final src = await pump(tester);
    final was = tester.getCenter(adas);
    final me = tester.getCenter(find.bySemanticsLabel('Your location'));
    expect((was - me - const Offset(40, -34)).distance, lessThan(1));
    await tester.drag(adas, const Offset(60, 60));
    await tester.pump();
    expect(src.last('map_move_sticker'), isNull);
    await tester.tap(find.byTooltip('Map settings'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Stickers'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('From Ada'));
    await tester.pumpAndSettle();
    expect(find.text('Small'), findsNothing);
    await tester.tap(find.text('Hide'));
    await tester.pump();
    expect(src.last('map_hide_sticker'), {'id': 9, 'from': 'ada'});
    await done(tester);
  });

  // Pictures, to look at:
  // SG_MAP_STICKER_SHOTS=<dir> flutter test test/map_stickers_test.dart
  final shots = Platform.environment['SG_MAP_STICKER_SHOTS'];
  testWidgets('pictures', skip: shots == null, (tester) async {
    final flutter = Platform.environment['FLUTTER_ROOT'] ?? '';
    for (final (family, file) in [('Roboto', 'Roboto-Regular.ttf'), ('Roboto', 'Roboto-Bold.ttf'), ('MaterialIcons', 'MaterialIcons-Regular.otf')]) {
      final bytes = File('$flutter/bin/cache/artifacts/material_fonts/$file').readAsBytesSync();
      await (FontLoader(family)..addFont(Future.value(ByteData.sublistView(bytes)))).load();
    }
    Future<void> shot(String name) async {
      // Twemoji's images decode off the fake clock.
      for (var i = 0; i < 5; i++) {
        await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 100)));
        await tester.pump();
      }
      final layer = tester.binding.renderViews.first.debugLayer! as OffsetLayer;
      final image = await tester.runAsync(() => layer.toImage(const Rect.fromLTWH(0, 0, 1080, 2200)));
      final png = await tester.runAsync(() => image!.toByteData(format: ui.ImageByteFormat.png));
      File('$shots/$name.png').writeAsBytesSync(png!.buffer.asUint8List());
    }

    final src = await pump(tester);
    await shot('map');
    await tester.tap(ours);
    await tester.pumpAndSettle();
    await shot('ours');
    await tester.longPressAt(const Offset(120, 300));
    await tester.pumpAndSettle();
    await shot('spot');
    src.picks.add(art('🦉'));
    await tester.tap(find.text('Put a sticker here'));
    await tester.pumpAndSettle();
    await shot('put');
    await done(tester);
  });
}
