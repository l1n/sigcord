// The friend map's playful half (lib/map_play), against made-up answers in
// core's shapes (friend_map::shape). What core counts, sends and words is
// tested there; here, that taps, holds, stories, asks, shakes and choices
// reach it as they should, and that what friends send shows once.
import 'dart:async';
import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/app_lock.dart';
import 'package:signal_guilds/enter_key.dart';
import 'package:signal_guilds/friend_map.dart' show FriendMapHub, MapSource;
import 'package:signal_guilds/map_play/burst_fx.dart';
import 'package:signal_guilds/map_play/incoming.dart';
import 'package:signal_guilds/map_play/map_story.dart';
import 'package:signal_guilds/map_play/meeting.dart';
import 'package:signal_guilds/map_play/moments.dart';
import 'package:signal_guilds/map_play/pins.dart';
import 'package:signal_guilds/map_play/play.dart';
import 'package:signal_guilds/map_play/quiet_map.dart';
import 'package:signal_guilds/map_play/seen_as.dart';
import 'package:signal_guilds/map_play/wheel.dart';
import 'package:signal_guilds/map_stickers.dart' show MapStickerFace;
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/shake.dart';

typedef Json = Map<String, dynamic>;

const wave = {'emoji': '👋', 'files': <String>[]};
const cake = {'emoji': '🍰', 'files': <String>[]};
const rules = {
  'hold_ms': 150,
  'press_ms': 350,
  'idle_ms': 2500,
  'most': 200,
  'quick': [wave, cake],
  'quick_most': 8,
  'quick_title': 'Your favourites',
  'quick_reset': 'Start over',
  'hint': 'Tap fast, or hold',
  'buzz_back': 'Buzz back',
};

/// A status's `full`, and a look's `doing`: what they're doing is bold.
List<Json> forLong(String doing, [String? rest]) => [
      {'text': doing, 'bold': true},
      if (rest != null) {'text': rest, 'bold': false},
    ];

Json burst({int id = 1, int count = 12, String kind = 'emoji', bool going = false, bool mine = false}) => {
      'aci': 'ada', 'name': 'Ada', 'mine': mine, 'id': id, 'kind': kind, 'art': kind == 'emoji' ? wave : null, //
      'count': count, 'counter': '×$count', 'line': 'Ada to you', 'going': going, 'full': false, 'at': 0,
    };

const ask = {
  'aci': 'ada', 'name': 'Ada', 'kind': 'hang', 'mine': false, 'at': 5, 'title': 'Ada wants to hang out', 'body': 'Around now, if you are', //
  'answers': [
    {'id': 'yes', 'label': "I'm in"},
    {'id': 'later', 'label': 'Maybe later'},
  ],
  'answer': null,
};

Json moment(String id, String line, {bool seen = false, List<List<double>> path = const [], List<Json> withWho = const []}) => {
      'id': id, 'kind': 'home', 'line': line, 'detail': null, 'at': 0, 'until': null, 'when': '3 h ago', //
      'lat': 37.8021, 'lon': -122.4479, 'path': path, 'with': withWho, 'seen': seen,
    };

class Source implements MapSource {
  Json view = {'burst_rules': rules, 'bursts': <Json>[], 'asks': <Json>[], 'shake': {'every_ms': 3000}};
  final calls = <(String, Json)>[];
  final answers = <String, dynamic Function(Json)>{};
  final moments = StreamController<Json>.broadcast(sync: true);

  Iterable<Json> of(String m) => calls.where((c) => c.$1 == m).map((c) => c.$2);

  @override
  Future<dynamic> call(String method, [Json params = const {}]) async {
    calls.add((method, params));
    if (answers[method] case final a?) return a(params);
    return switch (method) {
      'map_view' => {'view': view},
      'map_look' => {'palettes': <dynamic>[]},
      'map_burst' => {'id': 1, 'count': 1, 'counter': '×1', 'full': false},
      _ => null,
    };
  }

  @override
  Future<Uint8List?> tile(int z, int x, int y) async => null;
  @override
  Stream<Json> get events => moments.stream;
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
}

Widget face(String aci, String name, double size) => SizedBox.square(dimension: size, child: Text(name.isEmpty ? 'me' : name));

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  late Source src;
  late MapPlay play;
  late List<String> said;
  late List<MethodCall> felt;

  setUp(() {
    src = Source();
    said = [];
    felt = [];
    play = MapPlay(PlayHost(src: src, pinAt: (a) => a == null ? const Offset(200, 500) : const Offset(200, 100), say: said.add, reload: () async {}),
        fx: BurstFx(sprites: Sprites(), seed: 1));
    play.update(src.view);
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger.setMockMethodCallHandler(const MethodChannel('signal_guilds/feel'), (c) async {
      felt.add(c);
      return null;
    });
  });

  Future<void> show(WidgetTester tester, Widget w, {bool still = false}) async {
    tester.view.physicalSize = const Size(1080, 2200);
    tester.view.devicePixelRatio = 2.5;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(MaterialApp(
        home: Builder(
            builder: (c) => MediaQuery(
                data: MediaQuery.of(c).copyWith(disableAnimations: still),
                child: Scaffold(
                    body: Stack(children: [
                  Positioned.fill(child: Center(child: w)),
                  Positioned.fill(child: BurstLayer(fx: play.fx, bubble: Colors.white, ink: Colors.black)),
                ]))))));
  }

  Widget wheel({Json may = const {'buzz': true, 'burst': true}}) =>
      ThrowWheel(play: play, friend: {'aci': 'ada', 'name': 'Ada', 'play': may}, layer: () => null);

  group('throwing', () {
    testWidgets('one row at rest; Buzz held opens the wheel and buzzes on', (tester) async {
      await show(tester, wheel());
      expect(tester.getSize(find.byType(ThrowWheel)).height, 48);
      expect(find.byKey(const ValueKey('throw-edit')), findsNothing);
      final g = await tester.startGesture(tester.getCenter(find.byKey(const ValueKey('throw-buzz'))));
      await tester.pump(const Duration(milliseconds: 400));
      await tester.pump(const Duration(milliseconds: 300));
      expect(play.wheelOf.value, 'ada');
      expect(tester.getSize(find.byType(ThrowWheel)).height, greaterThan(120));
      final before = play.hits('ada').value;
      await tester.pump(const Duration(milliseconds: 600));
      expect(play.hits('ada').value, greaterThan(before + 2), reason: 'the same hold goes on');
      expect(felt.map((c) => c.method), isNot(contains('still')));
      await g.up();
      await tester.pumpAndSettle();
      expect(felt.last.method, 'still');
      play.dispose();
    });

    testWidgets('each tap throws one, and all of them reach core', (tester) async {
      // Core takes its time: what's tapped meanwhile goes with the next.
      final gate = Completer<Json>();
      src.answers['map_burst'] = (_) => gate.isCompleted ? {'full': false} : gate.future;
      await show(tester, wheel());
      for (var i = 0; i < 5; i++) {
        await tester.tap(find.byKey(const ValueKey('throw-0')));
        await tester.pump(const Duration(milliseconds: 60));
      }
      expect(play.fx.flying, 5);
      expect(src.of('map_burst').map((c) => c['taps']), [1]);
      gate.complete({'full': false});
      await tester.pump();
      expect(src.of('map_burst').map((c) => c['taps']), [1, 4]);
      expect(src.of('map_burst').last['art'], {'emoji': '👋'});
      await tester.pump(const Duration(milliseconds: 50));
      for (var i = 0; i < 20; i++) {
        await tester.pump(const Duration(milliseconds: 50));
      }
      expect(play.fx.tallies['ada']!.count, 5);
      expect(felt.where((c) => c.method == 'tap'), isNotEmpty);
      await tester.pumpAndSettle();
      expect(play.fx.busy, isFalse, reason: 'the count goes by itself, and nothing ticks on');
      play.dispose();
    });

    testWidgets('held, it repeats by core’s clock until let go, and says so', (tester) async {
      await show(tester, wheel());
      final g = await tester.startGesture(tester.getCenter(find.byKey(const ValueKey('throw-1'))));
      await tester.pump(const Duration(milliseconds: 351));
      await tester.pump(const Duration(milliseconds: 150));
      await tester.pump(const Duration(milliseconds: 150));
      await tester.pump(const Duration(milliseconds: 150));
      expect(src.of('map_burst').length, 4);
      expect(src.of('map_burst_end'), isEmpty);
      await g.up();
      await tester.pump();
      expect(src.of('map_burst_end').single, {'aci': 'ada'});
      await tester.pump(const Duration(seconds: 1));
      expect(src.of('map_burst').length, 4, reason: 'over');
      await tester.pumpAndSettle();
      play.dispose();
    });

    testWidgets('a held buzz hums and stops; full ends it; a refusal is said once', (tester) async {
      await show(tester, wheel());
      var g = await tester.startGesture(tester.getCenter(find.byKey(const ValueKey('throw-buzz'))));
      await tester.pump(const Duration(milliseconds: 351));
      expect(src.of('map_burst').first['art'], 'buzz');
      expect(felt.map((c) => c.method), contains('hum'));
      expect(play.humming.value, {'ada'});
      src.answers['map_burst'] = (_) => {'full': true};
      await tester.pump(const Duration(milliseconds: 150));
      await tester.pump(const Duration(milliseconds: 150));
      final n = src.of('map_burst').length;
      expect(felt.last.method, 'still');
      expect(play.humming.value, isEmpty);
      await tester.pump(const Duration(seconds: 1));
      expect(src.of('map_burst').length, n);
      await g.up();
      src.answers['map_burst'] = (_) => throw 'Wait a moment before the next one.';
      g = await tester.startGesture(tester.getCenter(find.byKey(const ValueKey('throw-buzz'))));
      await tester.pump(const Duration(milliseconds: 351));
      await tester.pump(const Duration(milliseconds: 600));
      await g.up();
      await tester.pumpAndSettle();
      expect(said, ['Wait a moment before the next one.']);
      play.dispose();
    });

    testWidgets('only what core allows is there; still, nothing flies but all is counted', (tester) async {
      await show(tester, wheel(may: const {'buzz': true, 'burst': false}));
      expect(find.byKey(const ValueKey('throw-buzz')), findsOneWidget);
      expect(find.byKey(const ValueKey('throw-0')), findsNothing);
      await show(tester, wheel(), still: true);
      await tester.tap(find.byKey(const ValueKey('throw-0')));
      await tester.tap(find.byKey(const ValueKey('throw-0')));
      expect(play.fx.flying, 0);
      expect(play.fx.tallies['ada']!.count, 2);
      await tester.pumpAndSettle();
      play.dispose();
    });

    testWidgets('the favourites: one put in, swapped, and the defaults back', (tester) async {
      await show(tester, wheel());
      play.wheelOf.value = 'ada';
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('throw-edit')));
      await tester.pumpAndSettle();
      // The cake is second: it changes places with the wave.
      src.picks.add(cake);
      await tester.tap(find.byKey(const ValueKey('quick-slot-0')));
      await tester.pump();
      expect(src.of('map_burst_quick').last, {
        'art': [
          {'emoji': '🍰'},
          {'emoji': '👋'}
        ]
      });
      src.picks.add({'emoji': '🔥', 'files': <String>[]});
      await tester.tap(find.byKey(const ValueKey('quick-slot-2')));
      await tester.pump();
      expect((src.of('map_burst_quick').last['art'] as List).length, 3);
      await tester.tap(find.byKey(const ValueKey('quick-reset')));
      await tester.pumpAndSettle();
      expect(src.of('map_burst_quick').last, {'art': <Object>[]});
      play.dispose();
    });
  });

  group('receiving', () {
    testWidgets('a friend’s burst rains once, and only what’s new of it', (tester) async {
      await show(tester, const SizedBox());
      play.update({...src.view, 'bursts': [burst(count: 5, going: true)]});
      play.update({...src.view, 'bursts': [burst(count: 5, going: true)]});
      for (var i = 0; i < 50; i++) {
        await tester.pump(const Duration(milliseconds: 50));
      }
      play.update({...src.view, 'bursts': [burst(count: 7)]});
      for (var i = 0; i < 25; i++) {
        await tester.pump(const Duration(milliseconds: 50));
      }
      expect(play.fx.tallies['']!.count, 7);
      expect(play.fx.tallies.containsKey('ada'), isFalse, reason: 'it lands on us');
      expect(felt.where((c) => c.method == 'tap').every((c) => (c.arguments as Map)['from'] == true), isTrue);
      await tester.pumpAndSettle();
      play.dispose();
    });

    testWidgets('their buzz is felt while it goes on, and goes back with a tap', (tester) async {
      await show(tester, Incoming(play: play, face: face, openShare: (_) {}));
      play.update({...src.view, 'bursts': [burst(kind: 'buzz', count: 3, going: true)]});
      await tester.pumpAndSettle();
      expect(find.text('Ada to you'), findsOneWidget);
      expect(find.text('×3'), findsOneWidget);
      expect(find.byIcon(Icons.vibration_rounded), findsOneWidget, reason: 'it says what');
      expect(felt.last.method, 'hum');
      expect((felt.last.arguments as Map)['from'], isTrue);
      await tester.tap(find.text('Buzz back'));
      await tester.pump();
      expect(src.of('map_burst').single, {'aci': 'ada', 'art': 'buzz', 'taps': 1});
      play.update({...src.view, 'bursts': [burst(kind: 'buzz', count: 3)]});
      expect(felt.last.method, 'still');
      play.update(src.view);
      await tester.pumpAndSettle();
      expect(find.textContaining('Ada to you'), findsNothing);
      play.dispose();
    });

    testWidgets('an ask and a burst from one friend are one row, swiped away until next time', (tester) async {
      play.update({...src.view, 'asks': [ask], 'bursts': [burst()]});
      await show(tester, Incoming(play: play, face: face, openShare: (_) {}));
      await tester.pumpAndSettle();
      expect(find.byType(FromFriend), findsOneWidget);
      expect(find.text('×12'), findsOneWidget);
      expect(tester.getSize(find.byType(FromFriend)).height, lessThan(88));
      await tester.drag(find.byType(FromFriend), const Offset(500, 0));
      await tester.pumpAndSettle();
      expect(find.byType(FromFriend), findsNothing);
      expect(src.of('map_answer'), isEmpty, reason: 'not an answer');
      play.update({...src.view, 'asks': [ask], 'bursts': [burst(id: 2)]});
      await tester.pumpAndSettle();
      expect(find.text('Ada to you'), findsOneWidget, reason: 'something new');
      expect(find.text('Ada wants to hang out'), findsNothing);
      play.dispose();
    });

    testWidgets('an ask is answered; yes to our location only opens the editor', (tester) async {
      Json? opened;
      play.update({...src.view, 'asks': [ask]});
      await show(tester, Incoming(play: play, face: face, openShare: (p) => opened = p));
      await tester.pumpAndSettle();
      expect(find.text('Ada wants to hang out'), findsOneWidget);
      src.answers['map_answer'] = (_) => {'open_share': false, 'said': 'Ada will know'};
      await tester.tap(find.text("I'm in"));
      await tester.pump();
      expect(src.of('map_answer').single, {'aci': 'ada', 'kind': 'hang', 'answer': 'yes'});
      expect(said, ['Ada will know']);
      expect(opened, isNull);
      src.answers['map_answer'] = (_) => {'open_share': true, 'said': null};
      await tester.tap(find.text("I'm in"));
      await tester.pump();
      expect(opened, {'aci': 'ada', 'name': 'Ada'});
      expect(src.of('map_share'), isEmpty);
      play.dispose();
    });
  });

  group('several waiting', () {
    Json from(String aci, String name, Json x) => {...x, 'aci': aci, 'name': name};
    Json grace() => from('grace', 'Grace', {...ask, 'title': 'Grace wants to hang out'});
    Json linus({String name = 'Linus'}) => from('linus', name, {
          ...ask, 'kind': 'location', 'title': '$name asks to see you on the map', //
          'answers': [
            {'id': 'yes', 'label': 'Choose what to share…', 'short': 'Share…'},
            {'id': 'later', 'label': 'Maybe later', 'short': 'Later'},
            {'id': 'never', 'label': "Don't let them ask again", 'short': 'Never'},
          ],
        });
    Json bea({int id = 1, int count = 2}) => from('bea', 'Bea', {...burst(id: id, count: count), 'line': 'Bea to you'});
    final more = find.byKey(const ValueKey('incoming-more'));
    Future<void> rows(WidgetTester tester, {List<Json> asks = const [], List<Json> bursts = const []}) async {
      play.update({...src.view, 'asks': asks, 'bursts': bursts});
      await tester.pumpAndSettle();
    }

    Future<void> up(WidgetTester tester) => show(tester, Incoming(play: play, face: face, openShare: (_) {}));

    testWidgets('one shows, an ask before a burst; the rest open and fold', (tester) async {
      await up(tester);
      await rows(tester, asks: [grace(), linus()], bursts: [burst()]);
      expect(find.byType(FromFriend), findsOneWidget);
      expect(find.text('Grace wants to hang out'), findsOneWidget);
      expect(find.descendant(of: more, matching: find.textContaining('2')), findsOneWidget);
      expect(tester.getSize(more).height, greaterThanOrEqualTo(44));
      await tester.tap(more);
      await tester.pumpAndSettle();
      expect(find.byType(FromFriend), findsNWidgets(3));
      final wide = {for (final e in find.byType(FromFriend).evaluate()) (e.renderObject! as RenderBox).size.width};
      expect(wide.length, 1, reason: 'all as wide');
      double y(String t) => tester.getTopLeft(find.text(t)).dy;
      expect(y('Grace wants to hang out'), lessThan(y('Linus asks to see you on the map')));
      expect(y('Linus asks to see you on the map'), lessThan(y('Ada to you')));
      await tester.tap(more);
      await tester.pumpAndSettle();
      expect(find.byType(FromFriend), findsOneWidget);
      play.dispose();
    });

    testWidgets('a swipe goes on to the next, and the last leaves nothing', (tester) async {
      await up(tester);
      await rows(tester, asks: [grace()], bursts: [burst()]);
      await tester.drag(find.byType(FromFriend), const Offset(500, 0));
      await tester.pumpAndSettle();
      expect(find.text('Ada to you'), findsOneWidget);
      expect(more, findsNothing);
      await tester.drag(find.byType(FromFriend), const Offset(-500, 0));
      await tester.pumpAndSettle();
      expect(find.byType(FromFriend), findsNothing);
      expect(src.of('map_answer'), isEmpty);
      play.dispose();
    });

    testWidgets('two throwing at once don’t trade places; a new burst comes to the front', (tester) async {
      await up(tester);
      await rows(tester, bursts: [burst(count: 3)]);
      // Newest first, as core sends them.
      await rows(tester, bursts: [bea(), burst(count: 3)]);
      expect(find.text('Bea to you'), findsOneWidget);
      await rows(tester, bursts: [burst(count: 9), bea()]);
      expect(find.text('Bea to you'), findsOneWidget, reason: 'Ada’s only grew');
      await rows(tester, bursts: [burst(id: 2, count: 1), bea()]);
      expect(find.text('Ada to you'), findsOneWidget);
      play.dispose();
    });

    testWidgets('a row coming down under a thumb takes no press yet', (tester) async {
      await up(tester);
      await rows(tester, asks: [grace()]);
      play.update({...src.view, 'asks': [linus(), grace()]});
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 100));
      await tester.tap(find.byKey(const ValueKey('answer-yes')), warnIfMissed: false);
      await tester.pumpAndSettle();
      expect(src.of('map_answer'), isEmpty);
      await tester.tap(find.byKey(const ValueKey('answer-later')));
      await tester.pump();
      expect(src.of('map_answer').single['aci'], 'linus');
      play.dispose();
    });

    for (final (what, scale) in [('usual', 1.0), ('largest', 2.0)]) {
      testWidgets('their words are whole on a narrow phone, text $what', (tester) async {
        await show(
            tester,
            Builder(
                builder: (c) => MediaQuery(
                    data: MediaQuery.of(c).copyWith(textScaler: TextScaler.linear(scale)),
                    child: SizedBox(width: 336, child: Incoming(play: play, face: face, openShare: (_) {})))));
        await rows(tester, asks: [linus(name: 'Wilhelmina')], bursts: [burst()]);
        for (final t in ['Wilhelmina asks to see you on the map', 'Share…', 'Later']) {
          final p = tester.renderObject<RenderParagraph>(find.descendant(of: find.text(t), matching: find.byType(RichText)));
          expect(p.didExceedMaxLines, isFalse, reason: t);
        }
        expect(tester.takeException(), isNull);
        play.dispose();
      });
    }

    testWidgets('a screen reader hears how many wait, and whether they’re open', (tester) async {
      final handle = tester.ensureSemantics();
      await up(tester);
      await rows(tester, asks: [grace(), linus()], bursts: [burst()]);
      final said = Pure.mapWaiting(3)?['say'] as String?;
      expect(tester.getSemantics(more), isSemantics(isButton: true, hasExpandedState: true, isExpanded: false, hasTapAction: true, label: said ?? '+2'));
      if (said != null) expect(tester.getSemantics(find.text('Grace wants to hang out')).value, said);
      await tester.tap(more);
      await tester.pumpAndSettle();
      expect(tester.getSemantics(more), isSemantics(isExpanded: true));
      handle.dispose();
      play.dispose();
    });
  });

  group('stories', () {
    Json story(List<Json> items) => {'aci': 'ada', 'name': 'Ada', 'title': "Ada's last 24 hours", 'items': items, 'empty': items.isEmpty ? 'Nothing yet' : null, 'note': 'Kept on this phone'};
    final sent = <(String, String)>[];
    Future<void> open(WidgetTester tester, {List<String?> who = const ['ada']}) async {
      sent.clear();
      await show(tester, Builder(
          builder: (c) => TextButton(
              onPressed: () => showMapStory(c, src: src, who: who, face: face, reply: (a, t) async {
                    sent.add((a, t));
                    return null;
                  }),
              child: const Text('open'))));
      await tester.tap(find.text('open'));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));
    }

    testWidgets('from the first unseen, on by a tap or by itself, back on the left, then closed', (tester) async {
      src.answers['map_story'] = (_) => story([moment('1', 'At home', seen: true), moment('2', 'Walked 1.2 km'), moment('3', 'Met Bea')]);
      await open(tester);
      expect(find.text('Walked 1.2 km'), findsOneWidget);
      final box = tester.getRect(find.byKey(const ValueKey('map-story-touch')));
      await tester.tapAt(box.centerLeft + const Offset(20, 0));
      await tester.pump(const Duration(milliseconds: 400));
      expect(find.text('At home'), findsOneWidget);
      await tester.tapAt(box.center);
      await tester.pump(const Duration(milliseconds: 400));
      // Held, it waits, however long.
      final g = await tester.startGesture(box.center);
      await tester.pump(const Duration(milliseconds: 600));
      await tester.pump(const Duration(seconds: 30));
      await g.up();
      await tester.pump(const Duration(milliseconds: 300));
      expect(find.text('Walked 1.2 km'), findsOneWidget);
      await tester.pump(const Duration(seconds: 6));
      await tester.pump(const Duration(milliseconds: 400));
      expect(find.text('Met Bea'), findsOneWidget);
      expect(src.of('map_story_seen').map((c) => c['item']), ['2', '1', '2', '3']);
      await tester.tapAt(box.center);
      await tester.pumpAndSettle();
      expect(find.byType(MapStoryScreen), findsNothing);
      play.dispose();
    });

    testWidgets('its time is said once, and whoever was there stands beside them', (tester) async {
      src.answers['map_story'] = (_) => story([
            {...moment('1', 'At the pier'), 'detail': 'for 26 min'},
            {...moment('2', 'Met Bea', withWho: [{'aci': 'bea', 'name': 'Bea'}]), 'kind': 'met', 'detail': 'for 50 min', 'until': 9},
            {...moment('3', 'Met you'), 'kind': 'met', 'with_us': true, 'until': 9},
          ]);
      await open(tester);
      expect(find.text('for 26 min'), findsOneWidget);
      expect(find.text('3 h ago'), findsNothing, reason: 'still there: its length says when it began');
      expect(find.text('Bea'), findsNothing);
      await tester.tapAt(tester.getCenter(find.byKey(const ValueKey('map-story-touch'))));
      await tester.pump(const Duration(milliseconds: 400));
      await tester.pump(const Duration(milliseconds: 400));
      expect(find.text('3 h ago'), findsOneWidget);
      expect(find.text('Bea'), findsOneWidget);
      expect(find.text('me'), findsNothing);
      await tester.tapAt(tester.getCenter(find.byKey(const ValueKey('map-story-touch'))));
      await tester.pump(const Duration(milliseconds: 400));
      await tester.pump(const Duration(milliseconds: 400));
      expect(find.text('me'), findsOneWidget, reason: 'it was us they met');
      await tester.tap(find.byKey(const ValueKey('map-story-close')));
      await tester.pumpAndSettle();
      play.dispose();
    });

    testWidgets('on a journey their face goes along the line', (tester) async {
      src.answers['map_story'] = (_) => story([moment('1', 'Walked 1.2 km', path: const [[37.8021, -122.4479], [37.8042, -122.4490], [37.8018, -122.4460]])]);
      await open(tester);
      // The top one is by the name; this is the one on the map.
      Offset on() => tester.getCenter(find.descendant(of: find.byType(QuietMap), matching: find.text('Ada')));
      // It sets out on the frame after it's there.
      await tester.pump(const Duration(milliseconds: 50));
      final early = on();
      await tester.pump(const Duration(milliseconds: 1000));
      final later = on();
      expect((later - early).distance, greaterThan(5));
      await tester.tap(find.byKey(const ValueKey('map-story-close')));
      await tester.pumpAndSettle();
      play.dispose();
    });

    testWidgets('a reply goes to our chat with them, and typing pauses it', (tester) async {
      src.answers['map_story'] = (_) => story([moment('1', 'At home')]);
      await open(tester);
      await tester.tap(find.byKey(const ValueKey('map-story-reply')));
      await tester.pump();
      await tester.pump(const Duration(seconds: 20));
      expect(find.text('At home'), findsOneWidget);
      await tester.enterText(find.byKey(const ValueKey('map-story-reply')), 'lovely\nview');
      // The keyboard's Enter starts a line; the button sends.
      expect(tester.testTextInput.setClientArgs!['inputAction'], 'TextInputAction.newline');
      await tester.testTextInput.receiveAction(TextInputAction.newline);
      await tester.pump();
      expect(sent, isEmpty);
      await tester.tap(find.byTooltip(Pure.mapWord('message')));
      await tester.pump();
      expect(sent, [('ada', 'lovely\nview')]);
      await tester.tap(find.byKey(const ValueKey('map-story-close')));
      await tester.pumpAndSettle();
      play.dispose();
    });

    testWidgets('ours has no reply, isn’t marked seen, and says when it’s empty', (tester) async {
      src.answers['map_story'] = (_) => {...story([]), 'aci': null};
      await open(tester, who: [null]);
      expect(src.of('map_story').single, isEmpty);
      expect(find.text('Nothing yet'), findsOneWidget);
      expect(find.byKey(const ValueKey('map-story-reply')), findsNothing);
      expect(src.of('map_story_seen'), isEmpty);
      await tester.tap(find.byKey(const ValueKey('map-story-close')));
      await tester.pumpAndSettle();
      play.dispose();
    });
  });

  testWidgets('a shake is a bump on the map, the debug log’s elsewhere, and a meeting shows on both', (tester) async {
    final told = <bool>[];
    const channel = MethodChannel('signal_guilds/shake');
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(channel, (c) async {
      told.add((c.arguments as Map)['on'] as bool);
      return true;
    });
    final shakes = ShakeToOpen()..set(false);
    src.answers['map_shake'] = (_) => {'near': <Json>[], 'bumped': <Json>[], 'line': 'No friend close enough'};
    await show(tester, ShakeToBump(play: play, face: face, shakes: shakes, child: const SizedBox.expand()));
    expect(told, [false, true], reason: 'listening for the map even with the debug log’s shake off');
    await shakes.shaken();
    await tester.pump();
    expect(find.text('No friend close enough'), findsOneWidget);
    // Shaken on and on: core hears one every `every_ms`.
    await shakes.shaken();
    expect(src.of('map_shake').length, 1);
    src.moments.add({'event': 'bump', 'shaken': true, 'from': 'ada', 'name': 'Ada', 'title': 'You and Ada bumped', 'body': '4 times now'});
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 900));
    expect(find.text('You and Ada bumped'), findsOneWidget);
    expect(find.text('No friend close enough'), findsNothing);
    expect(felt.map((c) => c.method), contains('meet'));
    await tester.tap(find.byKey(const ValueKey('meeting')));
    await tester.pumpAndSettle();
    expect(find.byType(Meeting), findsNothing);
    await tester.pumpWidget(const SizedBox());
    expect(told.last, isFalse);
    play.dispose();
  });

  // The second to shake gets both; which comes first isn't settled.
  for (final first in ['event', 'answer']) {
    testWidgets('the answer and the event of one shake are one meeting ($first first)', (tester) async {
      final shakes = ShakeToOpen()..set(false);
      const event = {'event': 'bump', 'shaken': true, 'from': 'ada', 'name': 'Ada', 'title': 'You and Ada bumped', 'body': '4 times now'};
      src.answers['map_shake'] = (_) {
        if (first == 'event') src.moments.add(event);
        return {'near': <Json>[], 'bumped': [{'aci': 'ada', 'name': 'Ada'}], 'line': 'Bumped with Ada!'};
      };
      await show(tester, ShakeToBump(play: play, face: face, shakes: shakes, child: const SizedBox.expand()));
      await shakes.shaken();
      await tester.pump(const Duration(milliseconds: 600));
      if (first == 'answer') src.moments.add(event);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 900));
      expect(find.byType(Meeting), findsOneWidget);
      expect(find.text('You and Ada bumped'), findsOneWidget);
      expect(find.text('Bumped with Ada!'), findsNothing);
      await tester.tap(find.byKey(const ValueKey('meeting')));
      await tester.pumpAndSettle();
      expect(find.byType(Meeting), findsNothing);
      expect(felt.where((c) => c.method == 'meet').length, 1, reason: 'felt once, and not begun again');
      await tester.pumpWidget(const SizedBox());
      play.dispose();
    });
  }

  group('sharing', () {
    final saved = <Json>[];
    Json seen(Json p) => {
          'aci': 'ada', 'name': 'Ada', 'title': 'How Ada sees you', 'line': 'line', //
          'pin': (p['share'] as Map?)?['mode'] == 'off' ? null : {'aci': 'me', 'name': 'You', 'mode': 'ghost', 'lat': null, 'lon': null, 'status': {'icon': 'ghost', 'line': 'On the map', 'full': forLong('On the map')}},
          'story': {'items': <Json>[]},
        };
    Future<void> chooser(WidgetTester tester, Json share) async {
      saved.clear();
      src.answers['map_seen_as'] = seen;
      await show(
          tester,
          ShareChooser(
              src: src,
              person: const {'aci': 'ada', 'name': 'Ada'},
              share: share,
              me: const [37.8, -122.4],
              face: face,
              save: (s) async {
                saved.add(s);
                return false;
              }));
      await tester.pumpAndSettle();
    }

    testWidgets('each choice shows before it’s saved, and only Save sends it', (tester) async {
      await chooser(tester, {'mode': 'off'});
      expect(find.byKey(const ValueKey('share-save')), findsNothing, reason: 'nothing to save, or to stop');
      expect(tester.getTopLeft(find.text('Ada').first).dy, lessThan(tester.getTopLeft(find.text('How Ada sees you')).dy), reason: 'whom it is about, then the preview');
      await tester.tap(find.byKey(const ValueKey('share-ghost')));
      await tester.pumpAndSettle();
      expect(find.text('On the map'), findsOneWidget);
      await tester.ensureVisible(find.byKey(const ValueKey('share-frozen')));
      await tester.tap(find.byKey(const ValueKey('share-frozen')));
      await tester.pumpAndSettle();
      expect((src.of('map_seen_as').last['share'] as Map)['frozen'], [37.8, -122.4]);
      expect(saved, isEmpty);
      expect(src.of('map_share'), isEmpty);
      await tester.ensureVisible(find.byKey(const ValueKey('share-save')));
      await tester.tap(find.byKey(const ValueKey('share-save')));
      await tester.pumpAndSettle();
      expect(saved.single['mode'], 'frozen');
      expect(saved.single['aci'], 'ada');
      play.dispose();
    });
  });

  testWidgets('the sheets hold the largest text on a narrow phone', (tester) async {
    src.answers['map_seen_as'] = (_) => {'aci': 'ada', 'name': 'Ada', 'title': 'How Ada sees you', 'line': 'Ada sees nothing.', 'pin': null, 'story': null};
    src.answers['map_sticker_shelf'] = (_) => [{'title': 'Emoji', 'art': [wave, cake]}];
    for (final sheet in <void Function(BuildContext)>[
      (c) => showFavourites(c, play),
      (c) => showShakeHow(c, const {'title': 'Bump by shaking', 'steps': ['Stand next to a friend. You both share exact locations with each other.', 'Shake both phones at the same time.', 'That counts as a meeting, right away.']}),
      (c) => showModalBottomSheet<void>(
          context: c,
          isScrollControlled: true,
          builder: (_) => ShareChooser(src: src, person: const {'aci': 'ada', 'name': 'Ada', 'detail': 'a number'}, share: const {'mode': 'precise'}, me: null, face: face, save: (_) async => true)),
    ]) {
      late BuildContext on;
      tester.view.physicalSize = const Size(900, 1500);
      tester.view.devicePixelRatio = 2.5;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(MaterialApp(
          key: UniqueKey(),
          builder: (c, w) => MediaQuery(data: MediaQuery.of(c).copyWith(textScaler: const TextScaler.linear(3)), child: w!),
          home: Builder(builder: (c) {
            on = c;
            return const SizedBox();
          })));
      sheet(on);
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
    }
    expect(find.text('a number'), findsNothing, reason: 'we share with them already');
    // The title keeps the width: the button is under it, not beside.
    final stop = find.byKey(const ValueKey('share-stop'));
    expect(tester.getTopLeft(stop).dy, greaterThan(tester.getBottomLeft(find.text(Pure.mapShareEditor('precise', null, located: false, name: 'Ada')['title'] as String? ?? 'Ada').last).dy - 1));
    play.dispose();
  });

  testWidgets('a status says how long, and the ring only shows with a story', (tester) async {
    await show(
        tester,
        Column(children: [
          StatusLine({'icon': 'home', 'line': 'At home', 'full': forLong('At home', ' for 2 h'), 'aside': 'The kettle has been on'}, aside: true),
          // A language that says how long first.
          StatusLine({'icon': 'work', 'line': 'Am Platz', 'full': forLong('Am Platz', ' für 3 h').reversed.toList()}),
          StatusLine({'icon': 'on_my_way', 'line': 'En route', 'full': forLong('En route', ' · encore environ 45 min de trajet')}),
          const StatusLine(null),
          const StoryRing(key: ValueKey('none'), story: {'count': 0, 'unseen': 0}, size: 40, child: SizedBox()),
          const StoryRing(key: ValueKey('some'), story: {'count': 4, 'unseen': 2}, size: 40, child: SizedBox()),
          const LookingLine(line: 'Ada is looking'),
        ]));
    await tester.pumpAndSettle();
    expect(find.textContaining('At home for\u00a02\u00a0h', findRichText: true), findsOneWidget);
    expect(find.textContaining('En route · encore environ 45\u00a0min de trajet', findRichText: true), findsOneWidget);
    expect(find.text('The kettle has been on'), findsOneWidget);
    Finder painted(String k) => find.descendant(of: find.byKey(ValueKey(k)), matching: find.byType(CustomPaint));
    expect(painted('none'), findsNothing);
    expect(painted('some'), findsOneWidget);
    expect(find.text('Ada is looking'), findsOneWidget);
    play.dispose();
  });

  group('moments elsewhere', () {
    final shown = <Map>[];
    setUp(() {
      shown.clear();
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger.setMockMethodCallHandler(const MethodChannel('signal_guilds/notify'), (c) async {
        if (c.method == 'show') shown.add(c.arguments as Map);
        return null;
      });
    });
    tearDown(() {
      FriendMapHub.mapOpen = false;
      TestWidgetsFlutterBinding.instance.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    });
    void away() {
      for (final s in [AppLifecycleState.inactive, AppLifecycleState.hidden, AppLifecycleState.paused]) {
        TestWidgetsFlutterBinding.instance.handleAppLifecycleStateChanged(s);
      }
    }

    test('away: one notification each, an ask’s with its answers; on the map: none', () async {
      final m = MapMoments(src, overlay: () => null, vibrate: () {});
      addTearDown(m.stop);
      const first = {'event': 'burst', 'from': 'ada', 'title': 'Ada sent you 👋', 'body': ''};
      const more = {'event': 'burst', 'from': 'ada', 'count': 9};
      away();
      await m.take(first);
      await m.take(more);
      expect(shown.length, 1, reason: 'core words only the first');
      src.view = {...src.view, 'asks': [ask]};
      await m.take({'event': 'ask', 'from': 'ada', 'kind': 'hang', 'title': 'Ada wants to hang out', 'body': ''});
      final map = shown.last['map'] as Map;
      expect((map['aci'], map['ask']), ('ada', 'hang'));
      expect(map['answers'], [
        {'id': 'yes', 'label': "I'm in", 'opens': false},
        {'id': 'later', 'label': 'Maybe later', 'opens': false}
      ]);
      expect(answerOpens('location', 'yes'), isTrue);
      TestWidgetsFlutterBinding.instance.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      FriendMapHub.mapOpen = true;
      await m.take(first);
      expect(shown.length, 2);
    });

    test('locked, those that are up say nothing of it; open again, all of it', () async {
      final dir = Directory.systemTemp.createTempSync('map-lock');
      final lock = AppLock.instance;
      File('${dir.path}/privacy.json').writeAsStringSync('{"on":true,"after":60}');
      lock.start(dir.path, fresh: true, sdk: 35);
      void open() {
        lock.tell(const {'do': 'unlock'});
        lock.tell({'do': 'answer', 'id': (lock.view['ask'] as Map)['id'], 'answer': 'yes'});
      }

      final m = MapMoments(src, overlay: () => null, vibrate: () {});
      addTearDown(() {
        m.stop();
        lock.start(null, fresh: true);
        dir.deleteSync(recursive: true);
      });
      open();
      away();
      src.view = {...src.view, 'asks': [ask]};
      await m.take({'event': 'ask', 'from': 'ada', 'kind': 'hang', 'title': 'Ada wants to hang out', 'body': 'now'});
      final said = shown.single;
      expect((said['title'], said['quiet']), ('Ada wants to hang out', null));
      lock.tell(const {'do': 'lock'});
      expect(shown.length, 2);
      expect((shown.last['id'], shown.last['title'], shown.last['body']), (said['id'], 'Friend map', 'Something new from a friend'));
      expect(shown.last['quiet'], true, reason: 'in its place, if it’s still up');
      expect(shown.last['map'], {'aci': 'ada'}, reason: 'nothing to press');
      await m.take({'event': 'bump', 'with': 'bea', 'from': 'bea', 'title': "You're with Bea", 'body': 'The first time on the map'});
      expect((shown.last['title'], shown.last['quiet']), ('Friend map', null));
      open();
      expect([for (final s in shown.skip(3)) (s['title'], s['quiet'])], [('Ada wants to hang out', true), ("You're with Bea", true)]);
      expect(shown[3]['map'], said['map']);
    });

    testWidgets('two at once elsewhere: one row, and one more', (tester) async {
      final nav = GlobalKey<NavigatorState>();
      await tester.pumpWidget(MaterialApp(navigatorKey: nav, home: const Text('a chat')));
      final m = MapMoments(src, overlay: () => nav.currentState?.overlay, vibrate: () {});
      src.view = {
        ...src.view,
        'bursts': [
          burst(count: 3),
          {...burst(), 'aci': 'bea', 'name': 'Bea', 'line': 'Bea to you'},
        ],
      };
      await m.take({'event': 'burst', 'from': 'ada', 'title': 'Ada sent you 👋'});
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 500));
      expect(find.byType(FromFriend), findsOneWidget);
      expect(find.text('Ada to you'), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('incoming-more')));
      await tester.pump(const Duration(milliseconds: 500));
      expect(find.byType(FromFriend), findsNWidgets(2));
      m.stop();
      await tester.pump(const Duration(seconds: 1));
    });

    testWidgets('elsewhere in the app it flies over what’s on screen, and goes', (tester) async {
      final nav = GlobalKey<NavigatorState>();
      await tester.pumpWidget(MaterialApp(navigatorKey: nav, home: const Text('a chat')));
      final m = MapMoments(src, overlay: () => nav.currentState?.overlay, vibrate: () {});
      src.view = {...src.view, 'bursts': [burst(count: 3)]};
      await m.take({'event': 'burst', 'from': 'ada', 'title': 'Ada sent you 👋'});
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 500));
      expect(find.text('Ada to you'), findsOneWidget);
      expect(find.text('×3'), findsOneWidget);
      expect(find.byType(MapStickerFace), findsOneWidget, reason: 'it says what');
      expect(shown, isEmpty);
      src.view = {...src.view, 'bursts': <Json>[]};
      for (var i = 0; i < 80; i++) {
        await tester.pump(const Duration(milliseconds: 50));
      }
      expect(find.text('Ada to you'), findsNothing);
      expect(find.text('a chat'), findsOneWidget);
      m.stop();
    });
  });
}
