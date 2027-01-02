// The friend map's pure-Dart pieces: draw-list decoding (the format in
// crates/guild-map/src/draw.rs), the camera, words, and the screen against
// a fake source (the FFI side is tested in guild-ffi's map.rs).
import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/enter_key.dart';
import 'package:signal_guilds/friend_map.dart';
import 'package:signal_guilds/map_draw.dart';
import 'package:signal_guilds/map_play/seen_as.dart' show ShareChooser;
import 'package:signal_guilds/native.dart' show NativeError;
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/theme.dart';

/// A draw list as guild-map writes one: a water square, a road, a label.
Uint8List sampleList({int z = 14, int x = 2619, int y = 6331}) {
  final b = BytesBuilder();
  void u8(int v) => b.addByte(v);
  void u16(int v) => b.add((ByteData(2)..setUint16(0, v, Endian.little)).buffer.asUint8List());
  void i16(int v) => b.add((ByteData(2)..setInt16(0, v, Endian.little)).buffer.asUint8List());
  void u32(int v) => b.add((ByteData(4)..setUint32(0, v, Endian.little)).buffer.asUint8List());
  void f32(double v) => b.add((ByteData(4)..setFloat32(0, v, Endian.little)).buffer.asUint8List());
  b.add(ascii.encode('SGMT'));
  u8(2);
  u8(z);
  u32(x);
  u32(y);
  u16(2);
  // Fill: water.
  u8(0);
  u32(0x9DD0EEFF);
  f32(0);
  f32(1.4);
  f32(15.5);
  u32(1);
  u32(4);
  for (final (px, py) in [(0, 0), (4096, 0), (4096, 2048), (0, 0)]) {
    i16(px);
    i16(py);
  }
  // Line: a road running off the tile's edge.
  u8(1);
  u32(0xFFFFFFFF);
  f32(2.8);
  f32(1.4);
  f32(0);
  u32(1);
  u32(2);
  i16(-20);
  i16(3000);
  i16(4200);
  i16(3000);
  u16(1);
  i16(2048);
  i16(1024);
  u8(12);
  u32(0x2F6F99FF);
  u8(40);
  final text = utf8.encode('Marina · 海');
  u16(text.length);
  b.add(text);
  return b.toBytes();
}

class FakeSource implements MapSource {
  FakeSource(this.view, {this.people = const []});
  Map<String, dynamic> view;
  /// Whom On My Way offers to tell.
  List<Map<String, dynamic>> people;
  String? trouble;
  /// Why a buzz fails, in core's words.
  String? buzzFails;
  /// Whom core offers to share with (map_pick), searched by name here.
  List<Map<String, dynamic>> picks = [];
  final calls = <(String, Map<String, dynamic>)>[];
  final controller = StreamController<Map<String, dynamic>>.broadcast();

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add((method, params));
    switch (method) {
      case 'map_view':
        return {'view': view, 'credits': [
            ['© OpenStreetMap contributors', 'https://www.openstreetmap.org/copyright']
          ], 'trouble': trouble};
      case 'map_buzz':
        if (buzzFails != null) throw NativeError(buzzFails!);
        return 'Buzzed ${params['aci'] == 'bea' ? 'Bea' : 'Ada'}';
      case 'map_pick':
        return [for (final p in picks) if ('${p['name']}'.toLowerCase().contains('${params['query']}'.toLowerCase())) p];
      case 'map_tick':
        return people;
      case 'map_enable':
        view = {...view, 'enabled': params['on']};
        return null;
      case 'map_visits':
        return <dynamic>[];
      case 'map_footprint':
        return <dynamic>[];
      case 'map_look':
        return {
          'land': 0xF5F1E8,
          'auto': ['paper', 'night'],
          'chosen': params['choose'] ?? 'auto',
          'palettes': [
            {'id': 'paper', 'label': 'Paper', 'dark': false, 'colors': <dynamic>[]},
            {
              'id': 'night',
              'label': 'Night',
              'dark': true,
              'colors': [
                [0xF5F1E8, 0x1B1D20],
                [0x9DD0EE, 0x1B3349],
                [0xFFFFFF, 0x3B4048],
              ]
            },
          ],
        };
      case 'map_source':
        view = {...view, 'source': params['on']};
        return null;
    }
    return null;
  }

  @override
  Future<Uint8List?> tile(int z, int x, int y) async => sampleList(z: z, x: x, y: y);
  @override
  Stream<Map<String, dynamic>> get events => controller.stream;
  @override
  Future<Uint8List?> avatar(String aci) async => null;
  @override
  bool get demo => true;
  @override
  late final enterKey = EnterKey((_, [__ = const {}]) async => false, () {});
  @override
  Future<Map<String, dynamic>?> pickArt(BuildContext context) async => null;
}

/// Core's words for choosing whom to share with (friend_map::person).
const pickWords = {
  'open': 'Share with someone…',
  'section': 'You share with',
  'nobody': 'No one yet.',
  'search': 'Search people',
  'empty': 'No one by that name.',
};

Map<String, dynamic> enabledView() => {
      'enabled': true,
      'source': true,
      'capture': 'background',
      'me': {'lat': 37.80195, 'lon': -122.4477, 'acc': 8, 'at': 0, 'battery': 80, 'charging': false, 'speed': null, 'place': 'Studio', 'weather': null},
      'friends': [
        {
          'aci': 'ada',
          'name': 'Ada',
          'mode': 'precise',
          'lat': 37.8021,
          'lon': -122.4479,
          'acc': 6,
          'at': DateTime.now().millisecondsSinceEpoch,
          'received': DateTime.now().millisecondsSinceEpoch,
          'battery': 81,
          'charging': false,
          'speed': 1.2,
          'heading': null,
          'weather': {'t': 13.4, 'c': 3, 'sky': 'Cloudy'},
          'place': null,
          'live': false,
          'trip': null,
          'bumps': 1,
          'together': true,
          'watching': false,
          'watching_you': false,
          'distance_m': 24.0,
          'stale': false,
          'look': {
            'near': '20 m away · just now',
            'line': 'With you',
            'pin': 'With you',
          },
          // Core's card lines (friend_map::words::facts), as the FFI sends them.
          'facts': [
            {'icon': 'distance', 'text': '20 m away'},
            {'icon': 'updated', 'text': 'Updated just now'},
            {'icon': 'battery', 'text': '81%'},
            {'icon': 'speed', 'text': '4 km/h'},
            {
              'icon': 'weather',
              'text': '13°C, cloudy',
              'credit': ['Weather data by Open-Meteo.com', 'https://open-meteo.com/']
            },
            {'icon': 'together', 'text': 'With you now · together once'},
          ],
        }
      ],
      'shares': [
        {'aci': 'ada', 'name': 'Ada', 'mode': 'precise', 'until': null, 'frozen': null, 'place_names': true, 'weather': false, 'on_trip': false, 'on': true}
      ],
      'pick_words': pickWords,
      'watchers': [],
      'trip': null,
      'places': [],
      'footprint': {'cells': 12, 'km2': 0.4, 'area': '0.4 km²', 'squares': '12 squares of about 1 ha explored', 'around': '4.7% of the area around you explored'},
    };

/// Ada's pin on the map.
final adasPin = find.byKey(const ValueKey('map-pin-ada'));

void main() {
  test('draw lists decode as guild-map writes them, and refuse junk', () {
    final bytes = sampleList();
    final d = DrawList.decode(bytes);
    expect((d.z, d.x, d.y), (14, 2619, 6331));
    expect(d.items.length, 2);
    expect((d.items[0].from, d.items[1].from), (15.5, 0.0));
    expect(d.items[0].fill, isTrue);
    expect(d.items[0].color, const Color(0xFF9DD0EE));
    expect(d.items[1].paths.single, [-20, 3000, 4200, 3000]);
    expect(d.items[1].width, closeTo(2.8, 1e-6));
    expect(d.labels.single.text, 'Marina · 海');
    expect(d.labels.single.color, const Color(0xFF2F6F99));
    for (final cut in [0, 3, 10, 20, bytes.length - 1]) {
      expect(() => DrawList.decode(Uint8List.sublistView(bytes, 0, cut)), throwsFormatException);
    }
  });

  test('the camera: screen round trips, turned too', () {
    final c = Camera(37.8027, -122.4485, 15);
    const s = Size(800, 600);
    expect(c.toScreen(37.8027, -122.4485, s), const Offset(400, 300));
    final (la, lo) = c.fromScreen(const Offset(123, 456), s);
    final back = c.toScreen(la, lo, s);
    expect(back.dx, closeTo(123, 1e-6));
    expect(back.dy, closeTo(456, 1e-6));
    // Turned a quarter: east is up.
    final e = Camera(37.8027, -122.4485, 15, 90);
    final up = e.toScreen(37.8027, -122.4385, s);
    expect(up.dx, closeTo(400, 1e-6));
    expect(up.dy, lessThan(100));
    final (ea, eo) = e.fromScreen(up, s);
    expect(ea, closeTo(37.8027, 1e-9));
    expect(eo, closeTo(-122.4385, 1e-9));
  });

  test('words are core’s', () {
    final now = DateTime.now();
    expect(Pure.mapAgo(now.millisecondsSinceEpoch - 5 * 60000, now: now), '5 min ago');
    expect(Pure.mapDistance(1250), '1.3 km');
    expect(Pure.mapEta(600), 'about 10 min');
    expect(Pure.mapShareLabel('approximate', now.millisecondsSinceEpoch + 30 * 60000, now: now), 'Approximate · for 30 more min');
    expect(Pure.mapShareLabel('off', null), 'Not sharing');
  });

  testWidgets('turning the map on is in view at any size of text, and the rest scrolls above it', (tester) async {
    addTearDown(tester.view.reset);
    for (final (screen, text) in [(const Size(411, 914), 1.0), (const Size(360, 640), 1.0), (const Size(360, 640), 2.0), (const Size(320, 568), 3.1), (const Size(800, 360), 2.0)]) {
      tester.view
        ..physicalSize = screen
        ..devicePixelRatio = 1
        ..padding = const FakeViewPadding(top: 32, bottom: 24);
      await tester.pumpWidget(MaterialApp(
          builder: (context, child) => MediaQuery(data: MediaQuery.of(context).copyWith(textScaler: TextScaler.linear(text)), child: child!),
          home: FriendMapScreen(source: FakeSource({'enabled': false, 'friends': [], 'shares': [], 'places': [], 'footprint': {}}))));
      await tester.pumpAndSettle();
      final button = find.widgetWithText(FilledButton, 'Turn On the Friend Map'), at = tester.getRect(button);
      expect(button.hitTestable(), findsOneWidget, reason: '$screen $text');
      expect(at.bottom, lessThanOrEqualTo(screen.height - 24), reason: 'over the phone’s bar: $screen $text');
      expect(at.height, lessThan(screen.height / 2), reason: 'room to read: $screen $text');
      final last = find.text('Map tiles and weather');
      await tester.scrollUntilVisible(last, 100, scrollable: find.byType(Scrollable).first, maxScrolls: 200);
      expect(tester.getRect(button), at, reason: 'it stays: $screen $text');
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox());
    }
  });

  testWidgets('off until turned on: the onboarding, then the map', (tester) async {
    final src = FakeSource({'enabled': false, 'friends': [], 'shares': [], 'places': [], 'footprint': {}});
    await tester.pumpWidget(MaterialApp(home: FriendMapScreen(source: src)));
    await tester.pumpAndSettle();
    expect(find.text('See where your friends are'), findsOneWidget);
    expect(src.calls.where((c) => c.$1 != 'map_view' && c.$1 != 'map_look'), isEmpty, reason: 'nothing happens before turning it on');
    await tester.tap(find.text('Turn On the Friend Map'));
    await tester.pumpAndSettle();
    expect(src.calls.map((c) => c.$1), contains('map_enable'));
    expect(find.text('See where your friends are'), findsNothing);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('a friend’s pin, their card, and a buzz', (tester) async {
    tester.view.physicalSize = const Size(1080, 2200);
    tester.view.devicePixelRatio = 2.5;
    addTearDown(tester.view.reset);
    final src = FakeSource(enabledView(), people: [
      {'aci': 'ada', 'name': 'Ada'}
    ]);
    await tester.pumpWidget(MaterialApp(home: FriendMapScreen(source: src)));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    // Whose map it is, each a link; and why it isn't loading, if so.
    final opened = <Object?>[];
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(const MethodChannel('signal_guilds/files'), (c) async {
      opened.add(c.arguments);
      return true;
    });
    await tester.tap(find.text('© OpenStreetMap contributors'));
    expect(opened, [
      {'url': 'https://www.openstreetmap.org/copyright'}
    ]);
    expect(find.textContaining('the map service'), findsNothing);
    src.trouble = 'Can’t reach the map service.';
    await tester.pump(const Duration(seconds: 2));
    await tester.pump();
    expect(find.text('Can’t reach the map service.'), findsOneWidget);
    src.trouble = null;
    await tester.pump(const Duration(seconds: 2));
    await tester.pump();
    expect(find.text('Can’t reach the map service.'), findsNothing);
    expect(find.text('81%'), findsNothing, reason: 'a battery that is neither low nor charging is no news');
    expect(src.calls.any((c) => c.$1 == 'map_view'), isTrue);
    // The pin: tap it, and Ada goes live while we look.
    await tester.tap(adasPin);
    await tester.pumpAndSettle();
    expect(src.calls.any((c) => c.$1 == 'map_watch' && c.$2['aci'] == 'ada' && c.$2['on'] == true), isTrue);
    // Her card is in reach of a thumb; everything else is on her page.
    expect(find.text('20 m away · just now'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('map-card-more')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('map-card-page')));
    await tester.pumpAndSettle();
    expect(find.text('13°C, cloudy'), findsOneWidget);
    expect(find.text('Weather data by Open-Meteo.com'), findsOneWidget);
    expect(find.text('With you now · together once'), findsOneWidget);
    await tester.tapAt(const Offset(200, 40));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Buzz'));
    await tester.pump();
    expect(src.calls.any((c) => c.$1 == 'map_buzz' && c.$2['aci'] == 'ada'), isTrue);
    // Moments show as a banner.
    // With core's words, as the FFI sends a moment.
    src.controller.add({'type': 'map', 'event': 'bump', 'name': 'Ada', 'count': 2, 'title': "You're with Ada", 'body': '2 times now'});
    await tester.pump();
    expect(find.text("You're with Ada · 2 times now"), findsOneWidget);
    await tester.pumpWidget(const SizedBox());
    expect(src.calls.any((c) => c.$1 == 'map_watch' && c.$2['on'] == false), isTrue, reason: 'stops watching on leaving');
    await tester.pump(const Duration(seconds: 7));
  });

  for (final here in [true, false]) {
    testWidgets('someone who doesn’t share back can be buzzed, source: $here', (tester) async {
      tester.view.physicalSize = const Size(1080, 2200);
      tester.view.devicePixelRatio = 2.5;
      addTearDown(tester.view.reset);
      Map<String, dynamic> share(String aci, bool buzz) =>
          {'aci': aci, 'name': aci == 'ada' ? 'Ada' : 'Bea', 'on': true, 'mode': 'precise', 'until': null, 'frozen': null, 'place_names': false, 'weather': false, 'on_trip': false, 'can_buzz': buzz, 'went': here ? 'Sent 5 min ago' : null};
      final src = FakeSource({
        ...enabledView(),
        'source': here,
        'shares': [share('ada', false), share('bea', true)]
      }, people: [
        {'aci': 'ada', 'name': 'Ada'},
        {'aci': 'bea', 'name': 'Bea'},
        {'aci': 'cy', 'name': 'Cy'}
      ]);
      await tester.pumpWidget(MaterialApp(home: FriendMapScreen(source: src)));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 100));

      Future<void> buzz() async {
        await tester.tap(find.text('Sharing'));
        await tester.pumpAndSettle();
        // Core's word on whether our location gets to them.
        expect(find.text('Sent 5 min ago'), findsNWidgets(here ? 2 : 0));
        // Bea alone: Ada has a card, and nothing's shared with Cy.
        expect(find.text('Buzz'), findsOneWidget);
        expect(find.ancestor(of: find.text('Buzz'), matching: find.widgetWithText(ListTile, 'Bea')), findsOneWidget);
        await tester.tap(find.text('Buzz'));
        await tester.pumpAndSettle();
        expect(find.byType(BottomSheet), findsNothing);
      }

      // One that didn't go says so, and not that it went.
      src.buzzFails = "Couldn't buzz Bea. Check your connection and try again.";
      await buzz();
      expect(find.text(src.buzzFails!), findsOneWidget);
      expect(find.text('Buzzed Bea'), findsNothing);
      src.buzzFails = null;
      await buzz();
      expect(find.text('Buzzed Bea'), findsOneWidget);
      expect(src.calls.where((c) => c.$1 == 'map_buzz').map((c) => c.$2['aci']), ['bea', 'bea']);
      await tester.pumpWidget(const SizedBox());
      await tester.pump(const Duration(seconds: 7));
    });
  }

  testWidgets('the share editor draws core’s modes, how long and extras', (tester) async {
    tester.view.physicalSize = const Size(1080, 2200);
    tester.view.devicePixelRatio = 2.5;
    addTearDown(tester.view.reset);
    final src = FakeSource({...enabledView(), 'source': true}, people: [
      {'aci': 'ada', 'name': 'Ada'}
    ]);
    await tester.pumpWidget(MaterialApp(home: FriendMapScreen(source: src)));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    await tester.tap(find.text('Sharing'));
    await tester.pumpAndSettle();
    await tester.tap(find.descendant(of: find.byType(BottomSheet), matching: find.text('Ada')));
    await tester.pumpAndSettle();
    // Ada's share: precise, always, place names on.
    final e = Pure.mapShareEditor('precise', null, located: false);
    // Sharing already, Off is a button of its own.
    expect(find.descendant(of: find.byKey(const ValueKey('share-stop')), matching: find.text(e['stop'] as String)), findsOneWidget);
    expect(find.byKey(const ValueKey('share-off')), findsNothing);
    for (final m in (e['modes'] as List).cast<Map>().where((m) => m['mode'] != 'off')) {
      final choice = find.byKey(ValueKey('share-${m['mode']}'));
      expect(find.descendant(of: choice, matching: find.text(m['label'] as String)), findsOneWidget);
      expect(tester.widget<Semantics>(find.ancestor(of: choice, matching: find.byType(Semantics)).first).properties.checked, m['chosen'], reason: '$m');
    }
    expect(find.text(e['explain'] as String), findsOneWidget);
    expect(tester.widget<ChoiceChip>(find.widgetWithText(ChoiceChip, 'Always')).selected, isTrue);
    expect(find.text((e['place_names'] as Map)['label'] as String), findsOneWidget);
    expect(find.text((e['weather'] as Map)['label'] as String), findsOneWidget);
    await tester.pumpWidget(const SizedBox());
    await tester.pump(const Duration(seconds: 7));
  });

  group('choosing whom to share with', () {
    final crowd = [
      for (var i = 0; i < 200; i++) {'aci': 'p$i', 'name': 'Person $i', 'detail': null, 'line': null},
      {'aci': 'sam1', 'name': 'Sam', 'detail': '+1 555 010 0102', 'line': '+1 555 010 0102'},
      {'aci': 'sam2', 'name': 'Sam', 'detail': 'Member of Family', 'line': 'Member of Family'},
    ];

    Future<FakeSource> open(WidgetTester tester, {bool enabled = true, bool here = true, Map<String, dynamic>? shareWith}) async {
      tester.view.physicalSize = const Size(1080, 2200);
      tester.view.devicePixelRatio = 2.5;
      addTearDown(tester.view.reset);
      final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(Whereabouts.ch, (call) async => call.method == 'state' ? {'precise': true, 'coarse': true, 'background': true} : null);
      addTearDown(() => messenger.setMockMethodCallHandler(Whereabouts.ch, null));
      final src = FakeSource({...enabledView(), 'enabled': enabled, 'source': here})..picks = crowd;
      await tester.pumpWidget(MaterialApp(home: FriendMapScreen(source: src, shareWith: shareWith)));
      await tester.pumpAndSettle(const Duration(milliseconds: 50), EnginePhase.sendSemanticsUpdate, const Duration(seconds: 5));
      return src;
    }

    Future<void> done(WidgetTester tester) async {
      await tester.pumpWidget(const SizedBox());
      await tester.pump(const Duration(seconds: 7));
    }

    testWidgets('only those we share with are listed; the rest are found by a search', (tester) async {
      final src = await open(tester);
      await tester.tap(find.text('Sharing'));
      await tester.pumpAndSettle();
      expect(find.byType(ListTile), findsOneWidget);
      expect(find.text('Person 1'), findsNothing);
      await tester.tap(find.byKey(const ValueKey('map-share-someone')));
      await tester.pumpAndSettle();
      // Drawn as it scrolls, not 200 at once.
      expect(tester.widgetList(find.byType(ListTile)).length, lessThan(40));
      await tester.enterText(find.byKey(const ValueKey('people-search')), 'sam');
      await tester.pump(const Duration(milliseconds: 200));
      await tester.pumpAndSettle();
      expect(find.text('Sam'), findsNWidgets(2));
      expect(find.text('+1 555 010 0102'), findsOneWidget);
      await tester.tap(find.text('Member of Family'));
      await tester.pumpAndSettle();
      // Their settings, saying which Sam; nothing's shared yet.
      expect(find.byType(ShareChooser), findsOneWidget);
      expect(find.text('Member of Family'), findsOneWidget);
      expect(src.calls.any((c) => c.$1 == 'map_share'), isFalse);
      await tester.tap(find.byKey(const ValueKey('share-precise')));
      await tester.pumpAndSettle();
      expect(src.calls.any((c) => c.$1 == 'map_share'), isFalse, reason: 'not before Save');
      await tester.ensureVisible(find.byKey(const ValueKey('share-save')));
      await tester.tap(find.byKey(const ValueKey('share-save')));
      await tester.pumpAndSettle();
      expect(src.calls.lastWhere((c) => c.$1 == 'map_share').$2['aci'], 'sam2');
      await done(tester);
    });

    testWidgets('a search that finds no one says so', (tester) async {
      await open(tester);
      await tester.tap(find.text('Sharing'));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('map-share-someone')));
      await tester.pumpAndSettle();
      await tester.enterText(find.byKey(const ValueKey('people-search')), 'zz');
      await tester.pump(const Duration(milliseconds: 200));
      await tester.pumpAndSettle();
      expect(find.text('No one by that name.'), findsOneWidget);
      await done(tester);
    });

    const sam = {'aci': 'sam1', 'name': 'Sam'};
    testWidgets('from their menu: their settings at once', (tester) async {
      await open(tester, shareWith: sam);
      expect(find.byType(ShareChooser), findsOneWidget);
      expect(find.text('+1 555 010 0102'), findsOneWidget);
      await done(tester);
    });

    testWidgets('from their menu, the map off: turning it on comes first', (tester) async {
      final src = await open(tester, enabled: false, shareWith: sam);
      expect(find.byType(ShareChooser), findsNothing);
      expect(src.calls.any((c) => c.$1 == 'map_enable' || c.$1 == 'map_share'), isFalse);
      await tester.tap(find.text('Turn On the Friend Map'));
      await tester.pumpAndSettle();
      expect(find.byType(ShareChooser), findsOneWidget);
      expect(src.calls.any((c) => c.$1 == 'map_share'), isFalse);
      await done(tester);
    });

    testWidgets('from their menu, another device shares: that comes first', (tester) async {
      final src = await open(tester, here: false, shareWith: sam);
      expect(find.byType(ShareChooser), findsNothing);
      await tester.tap(find.text('Share My Location from This Phone'));
      await tester.pumpAndSettle();
      expect(src.calls.any((c) => c.$1 == 'map_source'), isTrue);
      expect(find.byType(ShareChooser), findsOneWidget);
      await done(tester);
    });
  });

  testWidgets('our own pin is named, and follows our location', (tester) async {
    tester.view.physicalSize = const Size(1080, 2200);
    tester.view.devicePixelRatio = 2.5;
    addTearDown(tester.view.reset);
    final handle = tester.ensureSemantics();
    final src = FakeSource(enabledView());
    await tester.pumpWidget(MaterialApp(home: FriendMapScreen(source: src)));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    // Beside Ada we're one pin, which says so, and what she's doing.
    final pin = find.bySemanticsLabel('Your location');
    expect(pin, findsNothing);
    final both = find.bySemanticsLabel(RegExp('^You and Ada, .+'));
    expect(both, findsOneWidget);
    expect(find.text('You and Ada'), findsOneWidget);
    final was = tester.getCenter(both);
    // A fix 300 m north (the map doesn't follow; the pin does).
    src.view = {
      ...src.view,
      'me': {...(src.view['me'] as Map<String, dynamic>), 'lat': 37.80465},
    };
    await tester.pump(const Duration(seconds: 2));
    // It glides there.
    await tester.pumpAndSettle();
    final now = tester.getCenter(pin);
    expect(was.dy - now.dy, greaterThan(40), reason: 'north is up');
    expect(both, findsNothing);
    expect(find.bySemanticsLabel(RegExp('^Ada, .+')), findsWidgets);
    handle.dispose();
    await tester.pumpWidget(const SizedBox());
    await tester.pump(const Duration(seconds: 7));
  });

  test("a palette's colours stand in for the style's", () {
    const day = MapLook.day();
    const night = MapLook({0xF5F1E8: 0x1B1D20}, dark: true);
    expect(day.of(land), land);
    expect(night.of(land), const Color(0xFF1B1D20));
    expect(night.of(const Color(0x80F5F1E8)), const Color(0x801B1D20), reason: 'alpha is kept');
    expect(night.dark && !day.dark, isTrue);
  });

  testWidgets('another device is the source: this one offers to take over', (tester) async {
    tester.view.physicalSize = const Size(1080, 2200);
    tester.view.devicePixelRatio = 2.5;
    addTearDown(tester.view.reset);
    final src = FakeSource({...enabledView(), 'source': false}, people: [
      {'aci': 'ada', 'name': 'Ada'}
    ]);
    for (final p in palettes) {
      Palette.current = p;
      await tester.pumpWidget(MaterialApp(theme: buildTheme(p), home: FriendMapScreen(source: src)));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 100));
      expect(adasPin, findsOneWidget, reason: p.id);
    }
    Palette.current = defaultPalette;
    await tester.tap(find.text('Sharing'));
    await tester.pumpAndSettle();
    expect(find.text('Shared from another of your devices'), findsOneWidget);
    expect(find.byType(ListTile), findsNothing, reason: 'who sees it is chosen on the source');
    // A phone that has allowed the location already: no questions (they're
    // tested in location_disclosure_test.dart).
    final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(Whereabouts.ch, (call) async => call.method == 'state' ? {'precise': true, 'coarse': true, 'background': true} : null);
    addTearDown(() => messenger.setMockMethodCallHandler(Whereabouts.ch, null));
    await tester.tap(find.text('Share My Location from This Phone'));
    await tester.pumpAndSettle();
    expect(src.calls.any((c) => c.$1 == 'map_source' && c.$2['on'] == true), isTrue);
    await tester.pumpWidget(const SizedBox());
    await tester.pump(const Duration(seconds: 7));
  });
}
