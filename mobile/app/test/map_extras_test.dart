// What's around the friend map (map_extras.dart): the explored map, a month
// to share, comparing, closest friends, listening and the widgets' copy,
// against a fake source. The rules and words are core's (extras_tests.rs).
import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math' as math;
import 'dart:ui' as ui;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderRepaintBoundary;
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/friend_map.dart';
import 'package:signal_guilds/map_draw.dart';
import 'package:signal_guilds/map_explored.dart';
import 'package:signal_guilds/map_extras.dart';
import 'package:signal_guilds/map_listening.dart';
import 'package:signal_guilds/map_widgets.dart';
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/store.dart' show GuildStore;
import 'package:signal_guilds/theme.dart';

import 'friend_map_test.dart' show FakeSource, enabledView;
import 'map_screen_test.dart' show MapSrc, friend;

class ExtrasSource extends FakeSource {
  ExtrasSource() : super(enabledView());

  Uint8List? photo;

  /// Nobody on our map, and nowhere been.
  bool nobody = false;
  @override
  Future<Uint8List?> avatar(String aci) async => photo;

  final compared = <String>{}, heard = <String>{};
  bool closest = true;

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add((method, params));
    switch (method) {
      case 'map_look':
        return {'land': 0, 'night': <List<int>>[]};
      case 'map_explored':
        return {
          'title': 'Explored',
          'intro': "Where you've been",
          'empty': nobody ? 'Nothing yet. Go somewhere with the friend map on, and the map uncovers behind you.' : null,
          'stats': [
            {'value': '812', 'label': 'squares'}
          ],
          'around': '12% of the 20 km around you',
          'countries': [
            {'name': 'Japan', 'line': '2 of 47 regions', 'icon': '🇯🇵'}
          ],
          'regions': [],
          'cities': [],
          'months': [
            {'id': 202512, 'name': 'December 2025'}
          ],
          'most': [37.8, -122.4477, 12.0],
          'recap': 'Look back',
          'compare': {
            'title': 'Compare with friends',
            'one': 'Compare with them',
            'intro': 'Totals only',
            'nobody': 'Nobody',
            'rows': [
              {'aci': null, 'name': 'You', 'on': true, 'rank': null, 'line': '812 squares'},
              if (!nobody) {'aci': 'ada', 'name': 'Ada', 'on': compared.contains('ada'), 'rank': null, 'line': 'Wants to compare with you'},
            ],
          },
          'forget': "Forget where I've been",
          'forget_ask': 'For good.',
          'credit': ['Made with Natural Earth', 'https://www.naturalearthdata.com/'],
        };
      case 'map_explored_cells':
        return {
          'z': params['z'],
          'cells': [
            [params['x0'], params['y0']]
          ],
          'coarse': []
        };
      case 'map_recap':
        return recap;
      case 'map_compare':
        params['on'] == true ? compared.add(params['aci'] as String) : compared.remove(params['aci']);
        return null;
      case 'map_closest':
        return {
          'title': 'Closest friends',
          'intro': 'Only you',
          'on': closest,
          'switch': 'First',
          'empty': 'Nobody yet',
          'friends': [
            if (closest && !nobody) {'aci': 'ada', 'name': 'Ada'}
          ]
        };
      case 'map_set_closest':
        closest = params['on'] as bool;
        return null;
      case 'map_listening':
        return {
          'title': 'Listening',
          'intro': 'Friends you pick',
          'nobody': 'Nobody',
          'now': null,
          'cannot': "iPhones don't",
          'rows': [
            if (!nobody) {'aci': 'ada', 'name': 'Ada', 'on': heard.contains('ada'), 'line': 'Listening to Night Bus by Owls'}
          ],
          'ask': {
            'title': 'A big permission',
            'body': ['Why', 'What not', 'Who', 'How'],
            'go': 'Open settings',
            'not_now': 'Not now',
            'missing': 'Access is off',
            'settings': 'Settings',
          },
        };
      case 'map_listen_with':
        params['on'] == true ? heard.add(params['aci'] as String) : heard.remove(params['aci']);
        return null;
      case 'map_widget':
        return {
          'words': {
            'settings': 'Home screen widgets',
            'intro': 'Your friends',
            'one': 'Friend',
            'one_about': 'One',
            'several': 'Friends',
            'several_about': 'Several',
            'add': 'Add',
            'add_ios': 'Hold down on your home screen',
            'on_locked': 'Show on the locked screen',
            'on_locked_about': 'Off',
          }
        };
    }
    return super.call(method, params);
  }
}

final recap = <String, dynamic>{
  'id': 202512,
  'title': 'December 2025',
  'stats': [
    {'value': '41', 'label': 'new squares'}
  ],
  'names': 'New: 🇯🇵 Japan',
  'cells': [
    [5, 5],
    [6, 5]
  ],
  'words': {'share': 'Share picture', 'names': 'Show place names', 'squares': 'Show my squares', 'note': 'What they see'},
};

Widget app(Widget child) => MaterialApp(home: child);

class _WidgetGuild extends Fake implements Guild {
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    if (method == 'map_widget') return {'friends': [{'aci': 'ada', 'name': 'Ada', 'lat': 37.8, 'lon': -122.4, 'zoom': 14.0}]};
    return null;
  }

  /// The small map, still being drawn.
  final drawing = Completer<dynamic>();
  @override
  Future<dynamic> callApart(String method, [Map<String, dynamic> params = const {}]) => drawing.future;
  @override
  Stream<Map<String, dynamic>> get changes => const Stream.empty();
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test('explored squares are rubbed out of the cover', () async {
    final cam = Camera(37.8, -122.45, 14);
    // 128 across at this zoom.
    final (x, y) = tileXY(37.8, -122.45, 15);
    final p = ScratchPainter(camera: cam, veil: const Color(0xFF000000), glow: const Color(0xFFFF0000), layers: [
      (15, [(x.floor(), y.floor())])
    ]);
    final image = await paintToImage(p, const Size(400, 400));
    final px = (await image.toByteData(format: ui.ImageByteFormat.rawRgba))!;
    int alpha(int x, int y) => px.getUint8((y * 400 + x) * 4 + 3);
    expect(alpha(200, 200), 0, reason: 'where we are');
    expect(alpha(5, 5), 255, reason: 'far from it');
    // Its edge glows.
    var red = 0;
    for (var i = 0; i < 400 * 400; i++) {
      red = math.max(red, px.getUint8(i * 4));
    }
    expect(red, greaterThan(60));
  });

  test('a month is drawn as its biggest patch', () {
    final far = [for (var i = 0; i < 9; i++) (100 + i, 100), (20000, 9000)];
    expect(ShapePainter.patch(far), hasLength(9));
    expect(ShapePainter.patch(const []), isEmpty);
  });

  testWidgets('explored: names, a month, and choosing whom to compare with', (t) async {
    final src = ExtrasSource();
    await t.pumpWidget(app(ExploredScreen(source: src)));
    await t.pumpAndSettle();
    expect(src.calls.any((c) => c.$1 == 'map_explored_cells'), isTrue);
    expect(find.text('812'), findsOneWidget);
    await t.scrollUntilVisible(find.text('Wants to compare with you'), 200, scrollable: find.byType(Scrollable).first);
    await t.ensureVisible(find.byType(Switch).first);
    await t.pumpAndSettle();
    await t.tap(find.byType(Switch).first);
    await t.pumpAndSettle();
    expect(src.compared, {'ada'});
    await t.scrollUntilVisible(find.text('December 2025'), -200, scrollable: find.byType(Scrollable).first);
    await t.ensureVisible(find.text('December 2025'));
    await t.pumpAndSettle();
    await t.tap(find.text('December 2025'));
    await t.pumpAndSettle();
    expect(find.text('New: 🇯🇵 Japan'), findsOneWidget);
    // Squares only once asked for; names can go.
    Finder shape() => find.byWidgetPredicate((w) => w is CustomPaint && w.painter is ShapePainter);
    expect(shape(), findsNothing);
    expect(find.byWidgetPredicate((w) => w is CustomPaint && w.painter is RecapArt), findsOneWidget);
    await t.scrollUntilVisible(find.text('Share picture'), 200, scrollable: find.byType(Scrollable).first);
    await t.tap(find.text('Show my squares'));
    await t.tap(find.text('Show place names'));
    await t.pumpAndSettle();
    await t.scrollUntilVisible(shape(), -200, scrollable: find.byType(Scrollable).first);
    expect(find.text('New: 🇯🇵 Japan'), findsNothing);
  });

  testWidgets("explored opens where we've been most", (t) async {
    final src = ExtrasSource();
    await t.pumpWidget(app(ExploredScreen(source: src)));
    await t.pumpAndSettle();
    await t.pump(const Duration(milliseconds: 200));
    final box = src.calls.lastWhere((c) => c.$1 == 'map_explored_cells').$2;
    final n = 1 << (box['z'] as int), x = (-122.4477 + 180) / 360 * n;
    expect(box['z'], greaterThan(14));
    expect(box['x0'], lessThan(x));
    expect(box['x1'], greaterThan(x));
  });

  testWidgets('a month is shared as a picture', (t) async {
    String? shared;
    await t.pumpWidget(app(RecapScreen(recap: recap, share: (p) async => shared = p)));
    await t.pumpAndSettle();
    await t.scrollUntilVisible(find.text('Share picture'), 200, scrollable: find.byType(Scrollable).first);
    await t.pumpAndSettle();
    await t.runAsync(() async {
      await t.tap(find.text('Share picture'));
      for (var i = 0; i < 200 && shared == null; i++) {
        await Future<void>.delayed(const Duration(milliseconds: 20));
      }
    });
    expect(shared, endsWith('sigcord-202512.png'));
    final f = File(shared!);
    expect(f.readAsBytesSync().take(4), [0x89, 0x50, 0x4E, 0x47]);
    f.deleteSync();
  });

  testWidgets("a photo that wasn't there yet comes later", (t) async {
    final src = ExtrasSource();
    await t.pumpWidget(app(MapFace(source: src, aci: 'ada', name: 'Ada')));
    await t.pump();
    expect(find.text('A'), findsOneWidget);
    src.photo = base64Decode('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==');
    await t.pump(const Duration(seconds: 22));
    await t.pump();
    expect(find.text('A'), findsNothing);
  });

  testWidgets('closest friends can be turned off', (t) async {
    final src = ExtrasSource();
    await t.pumpWidget(app(ClosestScreen(source: src)));
    await t.pumpAndSettle();
    expect(find.text('Ada'), findsOneWidget);
    await t.tap(find.byType(Switch));
    await t.pumpAndSettle();
    expect(find.text('Ada'), findsNothing);
  });

  group('listening', () {
    /// `allowed`: null on a phone that can't.
    void phone(WidgetTester t, {required bool? allowed, List<String>? asked}) {
      t.binding.defaultBinaryMessenger.setMockMethodCallHandler(NowPlaying.ch, (c) async {
        if (allowed == null) throw MissingPluginException();
        asked?.add(c.method);
        return c.method == 'allowed' ? allowed : null;
      });
      addTearDown(() => t.binding.defaultBinaryMessenger.setMockMethodCallHandler(NowPlaying.ch, null));
    }

    testWidgets('the permission is explained before it is asked for', (t) async {
      final src = ExtrasSource(), asked = <String>[];
      phone(t, allowed: false, asked: asked);
      await t.pumpWidget(app(ListeningScreen(source: src)));
      await t.pumpAndSettle();
      await t.tap(find.byType(Switch));
      await t.pumpAndSettle();
      expect(find.text('A big permission'), findsOneWidget);
      expect(asked, isNot(contains('settings')));
      await t.tap(find.text('Not now'));
      await t.pumpAndSettle();
      expect(src.heard, isEmpty, reason: 'not now picks nobody');
      await t.tap(find.byType(Switch));
      await t.pumpAndSettle();
      await t.tap(find.text('Open settings'));
      await t.pumpAndSettle();
      expect(asked, contains('settings'));
      expect(src.heard, {'ada'});
      expect(find.text('Access is off'), findsOneWidget);
      await t.pumpWidget(const SizedBox());
    });

    testWidgets('an iPhone shows friends and offers no switch', (t) async {
      phone(t, allowed: null);
      await t.pumpWidget(app(ListeningScreen(source: ExtrasSource())));
      await t.pumpAndSettle();
      expect(find.text("iPhones don't"), findsOneWidget);
      expect(find.text('Listening to Night Bus by Owls'), findsOneWidget);
      expect(find.byType(Switch), findsNothing);
      await t.pumpWidget(const SizedBox());
    });
  });

  testWidgets('widgets: very large text keeps its words whole', (t) async {
    t.view.physicalSize = const Size(1080, 2400);
    t.view.devicePixelRatio = 2.625;
    addTearDown(t.view.reset);
    t.binding.defaultBinaryMessenger.setMockMethodCallHandler(MapWidgets.ch, (c) async => c.method == 'state' ? {'add': true, 'locked': false} : null);
    addTearDown(() => t.binding.defaultBinaryMessenger.setMockMethodCallHandler(MapWidgets.ch, null));
    await t.pumpWidget(app(MediaQuery(data: const MediaQueryData(size: Size(411, 914), textScaler: TextScaler.linear(2)), child: WidgetsScreen(source: ExtrasSource()))));
    await t.pumpAndSettle();
    // One line each: a word squeezed letter by letter would be taller.
    expect(t.getSize(find.text('Friends')).height, lessThan(70));
    expect(t.getSize(find.text('Friend')).height, lessThan(70));
  });

  testWidgets("widgets: added from here where the phone lets us, and private when locked", (t) async {
    final said = <MethodCall>[];
    var pin = true, locked = false;
    t.binding.defaultBinaryMessenger.setMockMethodCallHandler(MapWidgets.ch, (c) async {
      said.add(c);
      if (c.method == 'locked') locked = (c.arguments as Map)['on'] as bool;
      return c.method == 'state' ? {'count': 0, 'acis': <String>[], 'add': pin, 'locked': locked} : null;
    });
    addTearDown(() => t.binding.defaultBinaryMessenger.setMockMethodCallHandler(MapWidgets.ch, null));
    await t.pumpWidget(app(WidgetsScreen(source: ExtrasSource())));
    await t.pumpAndSettle();
    expect(t.widget<Switch>(find.byType(Switch)).value, isFalse);
    await t.tap(find.text('Add').first);
    await t.tap(find.byType(Switch));
    await t.pumpAndSettle();
    expect(said.where((c) => c.method == 'add').single.arguments, {'kind': 'one'});
    expect(locked, isTrue);
    pin = false;
    await t.pumpWidget(const SizedBox());
    await t.pumpWidget(app(WidgetsScreen(source: ExtrasSource())));
    await t.pumpAndSettle();
    expect(find.text('Hold down on your home screen'), findsOneWidget);
    expect(find.text('Add'), findsNothing);
  });

  test('an iPhone build without the widgets says so', () async {
    TestWidgetsFlutterBinding.ensureInitialized();
    final m = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    var none = true;
    m.setMockMethodCallHandler(MapWidgets.ch, (c) async => {'count': 0, 'none': none});
    addTearDown(() => m.setMockMethodCallHandler(MapWidgets.ch, null));
    addTearDown(() => MapWidgets.none = false);
    await MapWidgets.state();
    expect(MapWidgets.none, isTrue);
    none = false;
    await MapWidgets.state();
    expect(MapWidgets.none, isFalse);
  });

  // iOS doesn't say when a widget is added: opening the app fills it, with
  // the words before the pictures.
  testWidgets('a widget put there meanwhile is filled when the app is opened', (t) async {
    final calls = <String>[];
    var count = 0;
    t.binding.defaultBinaryMessenger.setMockMethodCallHandler(MapWidgets.ch, (c) async {
      calls.add(c.method);
      return c.method == 'state' ? {'count': count, 'empty': !calls.contains('put')} : null;
    });
    MapWidgets.start(GuildStore(_WidgetGuild()), ExtrasSource());
    await t.pump();
    expect(calls, isNot(contains('put')));
    for (final s in [AppLifecycleState.inactive, AppLifecycleState.hidden, AppLifecycleState.paused]) {
      t.binding.handleAppLifecycleStateChanged(s);
      await t.pump();
    }
    expect(calls, isNot(contains('put')), reason: 'none there yet');
    count = 1;
    for (final s in [AppLifecycleState.hidden, AppLifecycleState.inactive, AppLifecycleState.resumed]) {
      t.binding.handleAppLifecycleStateChanged(s);
      await t.pump();
    }
    expect(calls, contains('put'));
    await MapWidgets.stop();
    t.binding.defaultBinaryMessenger.setMockMethodCallHandler(MapWidgets.ch, null);
  });

  // With nobody on the map and nowhere been, to look at:
  // SG_MAP_SHOTS=<dir> flutter test test/map_extras_test.dart
  final shots = Platform.environment['SG_MAP_SHOTS'];
  testWidgets('pictures of the empty screens', skip: shots == null, (t) async {
    final flutter = Platform.environment['FLUTTER_ROOT'] ?? '';
    for (final (family, file) in [('Roboto', 'Roboto-Regular.ttf'), ('Roboto', 'Roboto-Bold.ttf'), ('MaterialIcons', 'MaterialIcons-Regular.otf')]) {
      final bytes = File('$flutter/bin/cache/artifacts/material_fonts/$file').readAsBytesSync();
      await (FontLoader(family)..addFont(Future.value(ByteData.sublistView(bytes)))).load();
    }
    await t.binding.setSurfaceSize(const Size(411, 860));
    addTearDown(() => t.binding.setSurfaceSize(null));
    t.binding.defaultBinaryMessenger.setMockMethodCallHandler(NowPlaying.ch, (c) async => c.method == 'allowed' ? true : null);
    addTearDown(() => t.binding.defaultBinaryMessenger.setMockMethodCallHandler(NowPlaying.ch, null));
    final src = ExtrasSource()..nobody = true;
    for (final (look, big) in [(lightPalette, 1.0), (darkPalette, 1.0), (darkPalette, 2.0)]) {
      Palette.current = look;
      for (final (name, screen) in [('explored', ExploredScreen(source: src)), ('closest', ClosestScreen(source: src)), ('listening', ListeningScreen(source: src))]) {
        final id = '$name-${look.id}-${big.round()}';
        await t.pumpWidget(RepaintBoundary(
          key: ValueKey(id),
          child: MaterialApp(theme: buildTheme(look), home: MediaQuery(data: MediaQueryData(size: const Size(411, 860), textScaler: TextScaler.linear(big)), child: screen)),
        ));
        await t.pumpAndSettle();
        final image = await t.runAsync(() => t.renderObject<RenderRepaintBoundary>(find.byKey(ValueKey(id))).toImage());
        final png = await t.runAsync(() => image!.toByteData(format: ui.ImageByteFormat.png));
        File('$shots/empty-$id.png').writeAsBytesSync(png!.buffer.asUint8List());
        await t.pumpWidget(const SizedBox());
      }
    }
    Palette.current = defaultPalette;
  });

  group("a widget's tap", () {
    Future<void> settle(WidgetTester t) async {
      for (var i = 0; i < 12; i++) {
        await t.pump(const Duration(milliseconds: 100));
      }
    }

    MapSrc two() => MapSrc([friend('ada', 'Ada', 37.80, -122.44), friend('bea', 'Bea', 37.81, -122.45)]);
    String? watched(MapSrc s) => s.calls.where((c) => c.$1 == 'map_watch' && c.$2['on'] == true).lastOrNull?.$2['aci'] as String?;

    testWidgets('opens the map on the friend', (t) async {
      final src = two();
      await t.pumpWidget(app(FriendMapScreen(source: src, at: 'bea')));
      await settle(t);
      expect(watched(src), 'bea');
      // The map's already open: another widget goes to its friend there.
      FriendMapHub.goTo!({'aci': 'ada'}, false);
      await settle(t);
      expect(watched(src), 'ada');
      await t.pumpWidget(const SizedBox());
      expect(FriendMapHub.goTo, isNull);
    });

    testWidgets("opens the map alone for someone who's stopped sharing", (t) async {
      final src = two();
      await t.pumpWidget(app(FriendMapScreen(source: src, at: 'gone')));
      await settle(t);
      expect(watched(src), isNull);
      FriendMapHub.goTo!({'aci': 'gone'}, false);
      await settle(t);
      expect(watched(src), isNull);
      expect(t.takeException(), isNull);
      await t.pumpWidget(const SizedBox());
    });

    testWidgets('says the map is off when it is', (t) async {
      final src = two();
      src.view = {...src.view, 'enabled': false, 'friends': []};
      await t.pumpWidget(app(FriendMapScreen(source: src, at: 'ada')));
      await settle(t);
      expect(find.text('See where your friends are'), findsOneWidget);
      expect(watched(src), isNull);
      await t.pumpWidget(const SizedBox());
    });
  });
}
