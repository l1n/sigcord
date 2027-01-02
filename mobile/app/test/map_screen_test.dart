// The friend map as the place itself (friend_map.dart): the map under
// everything, friends' pins, the sheet along its bottom, a friend's card
// and what can be done from it. Where pins go is core's (map_stage).

import 'dart:async';
import 'dart:ui' as ui;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/friend_map.dart';
import 'package:signal_guilds/map_canvas.dart';
import 'package:signal_guilds/map_card.dart';
import 'package:signal_guilds/map_draw.dart';
import 'package:signal_guilds/map_host.dart' show MapHost;
import 'package:signal_guilds/map_looks.dart' show MapColours;
import 'package:signal_guilds/map_meter.dart';
import 'package:signal_guilds/map_pins.dart';
import 'package:signal_guilds/map_sheet.dart';
import 'package:signal_guilds/map_slot_status.dart';
import 'package:signal_guilds/map_stage.dart' show MapSide;

import 'package:signal_guilds/pictures.dart' show Filling;
import 'package:signal_guilds/pure.dart';

import 'friend_map_test.dart' show FakeSource, sampleList, enabledView;
import 'map_play_test.dart' show forLong;

Map<String, dynamic> friend(String aci, String name, double? lat, double? lon, {Map<String, dynamic> look = const {}}) => {
      'aci': aci,
      'name': name,
      'mode': lat == null ? 'ghost' : 'precise',
      'lat': lat,
      'lon': lon,
      'acc': 8,
      'at': 0,
      'live': false,
      'stale': false,
      'facts': [],
      'look': {'near': '1 km away', 'line': '1 km away', ...look},
    };

class MapSrc extends FakeSource {
  MapSrc(List<Map<String, dynamic>> friends) : super({...enabledView(), 'friends': friends});
  bool refuses = false;

  /// Whose photo is to be had by now.
  final photos = <String, Uint8List>{};
  @override
  Future<Uint8List?> avatar(String aci) async => photos[aci];

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    if (method == 'open_dm') {
      calls.add((method, params));
      return 'dm-${params['member']}';
    }
    if (method == 'start_text') {
      calls.add((method, params));
      if (refuses) throw 'No connection';
      return 1;
    }
    if (method == 'map_search') {
      calls.add((method, params));
      return [
        {'kind': 'friend', 'id': 'bea', 'name': 'Bea', 'line': '1 km away'},
        {'kind': 'place', 'id': 'p1', 'name': 'Studio', 'line': 'Saved place', 'place': 'custom', 'lat': 37.90, 'lon': -122.40},
      ];
    }
    return super.call(method, params);
  }

  Map<String, dynamic>? last(String m) => calls.where((c) => c.$1 == m).lastOrNull?.$2;
}

extension on String {
  Iterable<String> get splitPairs => [for (var i = 0; i < length; i += 2) substring(i, i + 2)];
}

Finder pin(String aci) => find.byKey(ValueKey('map-pin-$aci'));
/// The middle of a friend's photo, or of our own dot.
Offset at(WidgetTester t, String who) => who == 'me' ? t.getCenter(find.bySemanticsLabel('Your location')) : t.getCenter(find.descendant(of: pin(who), matching: find.byType(CircleAvatar)).first);
Finder card(String aci) => find.byKey(ValueKey('map-card-$aci'));

Future<MapSrc> open(WidgetTester tester, List<Map<String, dynamic>> friends) async {
  tester.view.physicalSize = const Size(1080, 2200);
  tester.view.devicePixelRatio = 2.5;
  tester.view.padding = const FakeViewPadding(top: 80, bottom: 60);
  addTearDown(tester.view.reset);
  final src = MapSrc(friends);
  await tester.pumpWidget(MaterialApp(home: FriendMapScreen(source: src)));
  await tester.pumpAndSettle();
  return src;
}

Future<void> done(WidgetTester tester) async {
  await tester.pumpWidget(const SizedBox());
  await tester.pump(const Duration(seconds: 7));
}

// Us at the Marina (enabledView): a friend near, one off to the east, one
// nowhere.
final three = [
  friend('ada', 'Ada', 37.8040, -122.4460, look: {'line': 'On the move', 'pin': 'On the move'}),
  friend('bea', 'Bea', 37.8020, -122.2000),
  friend('cal', 'Cal', null, null, look: {'line': 'Location hidden', 'near': ''}),
];

void main() {
  testWidgets('the card is short at rest and opens on a drag up; the map takes the touches beside it', (tester) async {
    await open(tester, three);
    await tester.tap(pin('ada'));
    await tester.pumpAndSettle();
    double tall() => tester.getSize(find.byType(MapCard)).height;
    final rest = tall();
    expect(rest, lessThan(880 * 0.36));
    expect(find.byKey(const ValueKey('map-action-trip')), findsNothing);
    await tester.fling(find.byType(MapCard), const Offset(0, -120), 800);
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('map-action-trip')), findsOneWidget);
    expect(tall(), greaterThan(rest));
    await tester.fling(find.byType(MapCard), const Offset(0, 120), 800);
    await tester.pumpAndSettle();
    expect(tall(), rest);
    // However slowly, if it's far enough.
    await tester.timedDrag(find.byType(MapCard), const Offset(0, -90), const Duration(seconds: 2));
    await tester.pumpAndSettle();
    expect(tall(), greaterThan(rest));
    await tester.timedDrag(find.byType(MapCard), const Offset(0, 90), const Duration(seconds: 2));
    await tester.pumpAndSettle();
    expect(tall(), rest);
    // On the map: the card shuts.
    await tester.tapAt(const Offset(60, 200));
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    expect(find.byType(MapCard), findsNothing);
    await done(tester);
  });

  testWidgets('a photo that comes late, or changes, shows by itself', (tester) async {
    final src = await open(tester, three);
    MemoryImage? shown() => (tester.widget<CircleAvatar>(find.descendant(of: pin('ada'), matching: find.byType(CircleAvatar)).first).backgroundImage as Filling?)?.picture as MemoryImage?;
    expect(shown(), isNull, reason: 'a letter for now');
    // The smallest picture there is, twice over.
    final png = [for (final h in '89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d49444154789c6360000002000001e221bc330000000049454e44ae426082'.splitPairs) int.parse(h, radix: 16)];
    final one = Uint8List.fromList(png), two = Uint8List.fromList(png);
    for (final photo in [one, two]) {
      src.photos['ada'] = photo;
      await tester.pump(const Duration(seconds: 3));
      await tester.pump();
      expect(shown()?.bytes, same(photo));
    }
    // Not to be had for a moment: the one we have stays.
    src.photos.clear();
    await tester.pump(const Duration(seconds: 3));
    await tester.pump();
    expect(shown()?.bytes, same(two));
    await done(tester);
  });

  testWidgets('hemmed in on every side, a friend’s name is on their photo, and it opens them', (tester) async {
    // In pixels at the opening zoom.
    Map<String, dynamic> by(String aci, String name, double east, double north) => friend(aci, name, 37.8090 + north * 0.0000268, -122.4477 + east * 0.0000340);
    await open(tester, [
      by('ada', 'Ada', 0, 0),
      for (final (i, (e, n)) in const [(0.0, 66.0), (0.0, -66.0), (66.0, 0.0), (-66.0, 0.0), (66.0, 66.0), (-66.0, -66.0), (66.0, -66.0), (-66.0, 66.0)].indexed) by('f$i', 'Friend $i', e, n),
    ]);
    final stage = (tester.widget(find.byType(MapCanvas)) as MapCanvas).stage;
    expect(stage.spots.firstWhere((s) => s.keys.contains('ada')).side, MapSide.on);
    final name = find.descendant(of: pin('ada'), matching: find.text('Ada'));
    expect(name, findsOneWidget);
    expect((tester.getCenter(name) - at(tester, 'ada')).distance, lessThan(31));
    await tester.tapAt(tester.getCenter(name));
    await tester.pumpAndSettle();
    expect(card('ada'), findsOneWidget);
    await done(tester);
  });

  testWidgets('a friend’s card says it all, however large the text', (tester) async {
    final ada = {
      ...friend('ada', 'Ada', 37.8040, -122.4460),
      'status': {'icon': 'work', 'line': 'At your work, with you', 'short': 'At your work', 'full': forLong('At your work, with you', ' for 2 h')},
      'look': {'doing': forLong('At your work, with you', ' for 2 h'), 'near': '1 km away', 'line': 'At your work, with you'},
    };
    // (The tests' letters are wide, as a language's words can be long.)
    for (final large in [1.0, 1.5, 2.0, 3.1]) {
      tester.view.physicalSize = const Size(1080, 2200);
      tester.view.devicePixelRatio = 2.75;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(MaterialApp(
          key: UniqueKey(),
          builder: (c, w) => MediaQuery(data: MediaQuery.of(c).copyWith(textScaler: TextScaler.linear(large)), child: w!),
          home: FriendMapScreen(source: MapSrc([ada]))));
      await tester.pumpAndSettle();
      (tester.state(find.byType(FriendMapScreen)) as MapHost).select('ada');
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull, reason: '$large');
      final said = find.descendant(of: find.byType(MapCard), matching: find.textContaining('At your work, with you', findRichText: true));
      final text = tester.renderObject<RenderParagraph>(said.first);
      expect(text.didExceedMaxLines, isFalse, reason: '$large');
      await done(tester);
    }
  });

  testWidgets('the map’s colours hold however large the text', (tester) async {
    final src = MapSrc(three);
    for (final large in [1.0, 2.0, 3.2]) {
      await tester.pumpWidget(MaterialApp(home: MediaQuery(data: MediaQueryData(textScaler: TextScaler.linear(large)), child: Scaffold(body: Column(children: [MapColours(src: src)])))));
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull, reason: '$large');
      expect(find.byKey(const ValueKey('map-colours-auto')), findsOneWidget);
    }
  });

  testWidgets('the credits fold to an "i", which opens them', (tester) async {
    final src = MapSrc(three);
    await tester.pumpWidget(MaterialApp(home: FriendMapScreen(source: src)));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    expect(find.text('© OpenStreetMap contributors'), findsOneWidget);
    await tester.pump(const Duration(seconds: 5));
    expect(find.text('© OpenStreetMap contributors'), findsNothing);
    await tester.tap(find.byKey(const ValueKey('map-credits')));
    await tester.pump();
    expect(find.text('© OpenStreetMap contributors'), findsOneWidget);
    await done(tester);
  });

  testWidgets('the ground is drawn once and then only moved', (tester) async {
    await open(tester, three);
    final cells = (tester.widget(find.byType(MapCanvas)) as MapCanvas).tiles.cells;
    final had = cells.count;
    expect(had, greaterThan(0));
    await tester.drag(find.byType(MapCanvas), const Offset(8, 8));
    await tester.pumpAndSettle();
    expect(cells.count, lessThan(had * 2));
    for (var i = 0; i < 12; i++) {
      await tester.fling(find.byType(MapCanvas), Offset(i.isEven ? 300 : -300, 500), 3000);
      await tester.pumpAndSettle();
    }
    expect(cells.bytes, lessThan(140 << 20), reason: 'old ones go');
    await done(tester);
  });

  testWidgets('where a tile can’t be had, the wider one shows, until its own comes', (tester) async {
    final asked = <int>[];
    var up = false;
    final tiles = MapTiles((z, x, y) async {
      asked.add(z);
      return z == 11 || up && z == 14 ? sampleList() : null;
    }, patience: Duration.zero);
    final at = [Placed(14, 2620, 6333, 0, 0, 256)];
    void paint() {
      final rec = ui.PictureRecorder();
      tiles.cells.paint(Canvas(rec), const Size(256, 256), 0, at, const MapLook.day(), 1);
      rec.endRecording().dispose();
    }

    tiles.want(at);
    await tester.pump();
    expect(asked, [14, 13, 12, 11]);
    paint();
    expect(tiles.cells.count, greaterThan(0));
    final wide = tiles.cells.count;
    up = true;
    tiles.want(at);
    await tester.pump();
    expect(asked.last, 14);
    MapMeter.made = 0;
    paint();
    expect(MapMeter.made, greaterThan(0));
    expect(tiles.cells.count, wide);
    tiles.dispose();
  });

  testWidgets('while a tile is on its way, a wider one had ahead is shown, not bare land', (tester) async {
    final slow = Completer<Uint8List?>();
    final tiles = MapTiles((z, x, y) => z == 14 && x == 2621 ? slow.future : Future.value(sampleList()));
    void paint(Placed p) {
      final rec = ui.PictureRecorder();
      tiles.cells.paint(Canvas(rec), const Size(256, 256), 0, [p], const MapLook.day(), 1);
      rec.endRecording().dispose();
    }

    final here = Placed(14, 2620, 6333, 0, 0, 256), next = Placed(14, 2621, 6333, 0, 0, 256);
    tiles
      ..want([here])
      ..ahead([here]);
    await tester.pump();
    paint(here);
    final was = tiles.cells.count;
    // Never asked for before, and slow to come.
    tiles.want([next]);
    await tester.pump();
    paint(next);
    expect(tiles.cells.count, greaterThan(was));
    // Its own takes its place.
    final both = tiles.cells.count;
    slow.complete(sampleList());
    await tester.pump();
    MapMeter.made = 0;
    paint(next);
    expect((MapMeter.made > 0, tiles.cells.count), (true, both));
    tiles.dispose();
  });

  testWidgets('with a friend, our face stands by theirs in one pin', (tester) async {
    await open(tester, [friend('ada', 'Ada', 37.8020, -122.4477)]);
    expect(find.text('You and Ada'), findsOneWidget);
    // What the on-device tests find us by, alone or not.
    expect(find.bySemanticsIdentifier('map-me'), findsOneWidget);
    await tester.tap(pin('ada'));
    await tester.pumpAndSettle();
    expect(card('ada'), findsOneWidget);
    await done(tester);
  });

  testWidgets('the map fills the phone, behind its bars; nothing of ours is under them', (tester) async {
    await open(tester, three);
    expect(tester.getRect(find.byType(MapCanvas)), const Rect.fromLTWH(0, 0, 432, 880));
    expect(tester.getTopLeft(find.byTooltip('Close the map')).dy, greaterThanOrEqualTo(32));
    // The strip: everyone, with what they're doing for a screen reader,
    // over the phone's bar.
    for (final (aci, line) in [('ada', 'On the move'), ('bea', '1 km away'), ('cal', 'Location hidden')]) {
      final chip = find.byKey(ValueKey('map-strip-$aci'));
      await tester.ensureVisible(chip);
      await tester.pumpAndSettle();
      expect(find.bySemanticsLabel(RegExp('.*, $line')), findsWidgets);
      expect(tester.getBottomLeft(chip).dy, lessThanOrEqualTo(880 - 24));
    }
    // The sharing settings are behind their own button.
    expect(find.text('Turn Off the Friend Map'), findsNothing);
    await tester.tap(find.text('Sharing'));
    await tester.pumpAndSettle();
    expect(find.text('Turn Off the Friend Map'), findsOneWidget);
    await done(tester);
  });

  testWidgets('a tap flies there and stays; a swipe goes on; back shuts the card', (tester) async {
    final src = await open(tester, three);
    // Bea is off the screen: at its edge, with how far.
    final edge = find.byKey(const ValueKey('map-edge-bea'));
    expect(find.descendant(of: edge, matching: find.text('22 km')), findsOneWidget);
    expect(pin('bea'), findsNothing);
    await tester.tap(edge);
    await tester.pumpAndSettle();
    expect(card('bea'), findsOneWidget);
    expect(src.last('map_watch'), {'aci': 'bea', 'on': true});
    // In the middle of what the card leaves.
    final was = at(tester, 'bea');
    final top = tester.getTopLeft(find.byType(MapCard)).dy;
    expect(was.dx, closeTo(216, 1));
    expect(tester.getTopLeft(pin('bea')).dy, lessThan(top));
    expect(edge, findsNothing);
    // She moves: the map goes with her.
    src.view = {
      ...src.view,
      'friends': [three[0], friend('bea', 'Bea', 37.8060, -122.2000), three[2]]
    };
    await tester.pump(const Duration(seconds: 2));
    await tester.pumpAndSettle();
    expect((at(tester, 'bea') - was).distance, lessThan(1));

    await tester.fling(find.byType(MapCard), const Offset(-200, 0), 800);
    await tester.pumpAndSettle();
    expect(card('cal'), findsOneWidget, reason: 'hidden, but still a friend to write to');
    expect(src.calls.where((c) => c.$1 == 'map_watch').map((c) => (c.$2['aci'], c.$2['on'])), [('bea', true), ('bea', false), ('cal', true)]);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
    await tester.pumpAndSettle();
    expect(card('ada'), findsOneWidget, reason: 'round again');
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowLeft);
    await tester.pumpAndSettle();
    expect(card('cal'), findsOneWidget);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(find.byType(MapCard), findsNothing);
    expect(find.byType(FriendMapScreen), findsOneWidget);
    await done(tester);
  });

  testWidgets('a message from the card goes to the 1:1 chat, and the map stays', (tester) async {
    final src = await open(tester, three);
    await tester.tap(pin('ada'));
    await tester.pumpAndSettle();
    final box = find.byKey(const ValueKey('map-message'));
    expect(find.text('Message Ada'), findsOneWidget);
    src.refuses = true;
    await tester.enterText(box, 'nearly there');
    // The keyboard's Enter starts a line, as in any message box.
    expect(tester.testTextInput.setClientArgs!['inputAction'], 'TextInputAction.newline');
    await tester.testTextInput.receiveAction(TextInputAction.newline);
    await tester.pumpAndSettle();
    expect(src.last('start_text'), isNull);
    await tester.enterText(box, 'nearly there\ntwo minutes');
    await tester.tap(find.byTooltip('Message'));
    await tester.pumpAndSettle();
    expect(find.text('No connection'), findsOneWidget);
    expect(find.text('nearly there\ntwo minutes'), findsOneWidget, reason: 'what was typed stays');
    src.refuses = false;
    await tester.tap(find.byTooltip('Message'));
    await tester.pumpAndSettle();
    expect(src.last('open_dm'), {'member': 'ada'});
    expect(src.last('start_text'), {'group': 'dm-ada', 'text': 'nearly there\ntwo minutes'});
    expect(find.text('Sent to Ada'), findsOneWidget);
    expect(find.text('nearly there\ntwo minutes'), findsNothing);
    expect(card('ada'), findsOneWidget);
    await done(tester);
  });

  testWidgets('friends at one spot are one pin, which opens out', (tester) async {
    await open(tester, [
      {
        ...friend('ada', 'Ada', 37.80400, -122.4460, look: {'line': 'Walking'}),
        'status': {'icon': 'walking', 'line': 'Walking'},
      },
      friend('bea', 'Bea', 37.80401, -122.4460),
      friend('cal', 'Cal', 37.80400, -122.44601),
    ]);
    expect(pin('ada'), findsNothing);
    // Each one's line is said, though there's room only for marks.
    expect(find.bySemanticsLabel('Ada, Bea and Cal. Ada, Walking. Bea, 1 km away. Cal, 1 km away.'), findsOneWidget);
    expect(find.descendant(of: find.byType(MapPins), matching: find.byType(MapDoing)), findsNWidgets(3));
    await tester.tap(find.text('Ada, Bea and Cal'));
    await tester.pumpAndSettle();
    for (final a in ['ada', 'bea', 'cal']) {
      expect(pin(a), findsOneWidget);
    }
    await tester.tap(pin('cal'));
    await tester.pumpAndSettle();
    expect(card('cal'), findsOneWidget);
    await done(tester);
  });

  testWidgets('a face takes touches to its very edge, whichever side its words are on', (tester) async {
    // In pixels at the opening zoom: 72 east or north is a pin's width.
    Map<String, dynamic> by(String aci, double east, double north) => friend(aci, aci, 37.8090 + north * 0.0000268, -122.4477 + east * 0.0000340);
    final seen = <MapSide>{};
    for (final around in [
      <(double, double)>[],
      [(0.0, -70.0)],
      [(0.0, -70.0), (0.0, 70.0)],
      [(0.0, -70.0), (0.0, 70.0), (70.0, 0.0)],
      [(0.0, -70.0), (0.0, 70.0), (70.0, 0.0), (-70.0, 0.0)],
    ]) {
      await open(tester, [by('ada', 0, 0), for (final (i, (e, n)) in around.indexed) by('b$i', e, n)]);
      final stage = (tester.widget(find.byType(MapCanvas)) as MapCanvas).stage;
      final spot = stage.spots.firstWhere((s) => s.keys.length == 1 && s.keys[0] == 'ada');
      seen.add(spot.side);
      final middle = at(tester, 'ada');
      expect((middle - spot.at).distance, lessThan(2), reason: '${spot.side}: the face is on the spot');
      for (final to in const [Offset(0, -24), Offset(0, 24), Offset(-24, 0), Offset(24, 0)]) {
        await tester.tapAt(middle + to);
        await tester.pump(const Duration(milliseconds: 50));
        expect((tester.state(find.byType(FriendMapScreen)) as MapHost).selected, 'ada', reason: '${spot.side} $to');
        (tester.state(find.byType(FriendMapScreen)) as MapHost).select(null);
        await tester.pump();
        stage.act('go', {'lat': 37.8020, 'lon': -122.4477, 'zoom': 15.0});
        await tester.pumpAndSettle();
      }
      await done(tester);
    }
    expect(seen, MapSide.values.toSet());
  });

  testWidgets('near us, and with large text, what a friend is doing is still in words', (tester) async {
    for (final large in [1.0, 1.3, 2.0]) {
      tester.platformDispatcher.textScaleFactorTestValue = large;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      await open(tester, [
        {
          ...friend('ada', 'Ada', 37.80394, -122.4492, look: {'line': 'Walking'}),
          // Short: the tests' letters are as wide as they're tall.
          'status': {'icon': 'walking', 'line': 'Walking', 'short': 'Walk'},
        },
        friend('bea', 'Bea', 37.80394, -122.4462),
      ]);
      expect(find.descendant(of: pin('ada'), matching: find.text('Walk')), findsOneWidget, reason: '$large');
      // Its face and its words both open their card.
      for (final touch in [at(tester, 'ada') - const Offset(0, 18), at(tester, 'ada') + const Offset(0, 18), tester.getCenter(find.descendant(of: pin('ada'), matching: find.text('Walk')))]) {
        await tester.tapAt(touch);
        await tester.pumpAndSettle();
        expect(card('ada'), findsOneWidget, reason: '$large $touch');
        await tester.binding.handlePopRoute();
        await tester.pumpAndSettle();
        await tester.tap(find.byTooltip(Pure.mapWord('locate')));
        await tester.pumpAndSettle();
      }
      // The strip says it too: written if it fits, to a screen reader always.
      final head = find.byKey(const ValueKey('map-strip-ada'));
      expect(find.descendant(of: head, matching: find.text('Walk')), large == 1.0 ? findsOneWidget : anything);
      expect(find.ancestor(of: head, matching: find.bySemanticsLabel('Ada, Walking')), findsOneWidget);
      expect(tester.takeException(), isNull);
      await done(tester);
    }
  });

  testWidgets('a battery shows when it’s news', (tester) async {
    await open(tester, [
      friend('ada', 'Ada', 37.8040, -122.4460, look: {
        'battery': {'text': '9%', 'low': true, 'charging': false}
      })
    ]);
    expect(find.descendant(of: pin('ada'), matching: find.text('9%')), findsOneWidget);
    await done(tester);
  });

  testWidgets('the search: friends and saved places, and going to one', (tester) async {
    final src = await open(tester, three);
    await tester.tap(find.byKey(const ValueKey('map-search-open')));
    await tester.pumpAndSettle();
    // Everyone, before a word's typed.
    expect(find.byKey(const ValueKey('map-row-ada')), findsOneWidget);
    await tester.enterText(find.byKey(const ValueKey('map-search')), 'be');
    await tester.pumpAndSettle();
    expect(src.last('map_search'), {'query': 'be'});
    expect(find.byKey(const ValueKey('map-row-ada')), findsNothing);
    expect(find.byKey(const ValueKey('map-row-bea')), findsOneWidget);
    await tester.tap(find.text('Studio'));
    await tester.pumpAndSettle();
    // Ada was in sight; the map has gone to the studio, 10 km north.
    expect(pin('ada'), findsNothing);
    expect(tester.getSize(find.byType(MapSheet)).height, 880);
    expect(find.byKey(const ValueKey('map-strip-ada')), findsOneWidget, reason: 'the sheet is down again');
    await done(tester);
  });

  testWidgets('Back lowers the friends’ list before it leaves the map', (tester) async {
    await open(tester, three);
    for (final back in [() => tester.binding.handlePopRoute(), () => tester.sendKeyEvent(LogicalKeyboardKey.escape)]) {
      await tester.drag(find.byKey(const ValueKey('map-strip-ada')), const Offset(0, -400));
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('map-row-ada')), findsOneWidget);
      await back();
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('map-row-ada')), findsNothing);
      expect(find.byKey(const ValueKey('map-strip-ada')), findsOneWidget);
    }
    await done(tester);
  });

  testWidgets('one thumb zooms: two taps, or the second held and slid', (tester) async {
    await open(tester, three);
    double apart() => (at(tester, 'ada') - at(tester, 'me')).distance;
    final was = apart();
    const spot = Offset(120, 420);
    await tester.tapAt(spot);
    await tester.pump(const Duration(milliseconds: 80));
    await tester.tapAt(spot);
    await tester.pumpAndSettle();
    expect(apart(), closeTo(was * 2, 12));
    await tester.tapAt(spot);
    await tester.pump(const Duration(milliseconds: 80));
    final g = await tester.startGesture(spot);
    for (var i = 0; i < 10; i++) {
      await g.moveBy(const Offset(0, -10));
      await tester.pump(const Duration(milliseconds: 16));
    }
    await tester.pump(const Duration(milliseconds: 200));
    await g.up();
    await tester.pumpAndSettle();
    expect(apart(), lessThan(was * 1.3));
    await done(tester);
  });

  testWidgets('less motion: there at once', (tester) async {
    tester.platformDispatcher.accessibilityFeaturesTestValue = const FakeAccessibilityFeatures(disableAnimations: true);
    addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
    await open(tester, three);
    await tester.tap(find.byKey(const ValueKey('map-edge-bea')));
    await tester.pump();
    await tester.pump();
    expect(pin('bea'), findsOneWidget);
    await tester.pump();
    expect(at(tester, 'bea').dx, closeTo(216, 1));
    await done(tester);
  });
}
