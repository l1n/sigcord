// The app's screens in the stores' pictures: the app itself, on core's
// garden (guild_core::demo::garden), drawn straight to files at whatever
// size a store wants. No phone and no emulator: it runs as a test does, on
// the core library built for this Mac.
//
// Not among the tests (test/): `./dev listing` runs it, and says in the
// environment what to draw and where (scripts/listing/make.py).

import 'dart:async';
import 'dart:convert';
import 'dart:ffi' show DynamicLibrary;
import 'dart:io';
import 'dart:ui' as ui;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/foundation.dart' show debugDefaultTargetPlatformOverride;
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/appearance.dart';
import 'package:signal_guilds/call_ui.dart';
import 'package:signal_guilds/calls.dart' show NativeCalls;
import 'package:signal_guilds/emoji.dart';
import 'package:signal_guilds/events.dart';
import 'package:signal_guilds/friend_map.dart';
import 'package:signal_guilds/home.dart';
import 'package:signal_guilds/map_names.dart' show mapTypeface;
import 'package:signal_guilds/native.dart';
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/store.dart';
import 'package:signal_guilds/theme.dart';
import 'package:signal_guilds/trays.dart';
import 'package:signal_guilds/video.dart' show VideoView;

String need(String k) => Platform.environment[k] ?? (throw StateError('$k is not set: this runs under ./dev listing'));

void main() {
  // Real time: core answers from its own threads.
  final binding = LiveTestWidgetsFlutterBinding.ensureInitialized();
  binding.framePolicy = LiveTestWidgetsFlutterBindingFramePolicy.fullyLive;

  testWidgets('the stores’ screens', timeout: const Timeout(Duration(minutes: 10)), (tester) async {
    // {width, height (pixels), dpr, top, bottom (points), ios}, scripts/listing/pictures.py.
    final screen = jsonDecode(need('SG_LISTING_SCREEN')) as Map<String, dynamic>;
    final art = need('SG_LISTING_ART'), out = need('SG_LISTING_OUT');
    final dpr = (screen['dpr'] as num).toDouble();
    final size = Size((screen['width'] as num).toDouble(), (screen['height'] as num).toDouble());
    final insets = FakeViewPadding(top: (screen['top'] as num) * dpr, bottom: (screen['bottom'] as num) * dpr);
    final ios = screen['ios'] == true;
    debugDefaultTargetPlatformOverride = ios ? TargetPlatform.iOS : TargetPlatform.android;
    tester.view
      ..physicalSize = size
      ..devicePixelRatio = dpr
      ..padding = insets
      ..viewPadding = insets;
    await binding.setSurfaceSize(size / dpr);

    await _fonts(ios);
    await Twemoji.load();
    NativeCalls.quiet = true;
    final cameras = await _cameras(art, binding);
    DynamicLibrary.open(Pure.hostLibrary);
    Appearance.instance.load(null);
    Appearance.instance.choose('nested');

    final data = Directory.systemTemp.createTempSync('sg-listing');
    addTearDown(() => data.deleteSync(recursive: true));
    final guild = await Guild.start({'mode': 'demo', 'live': false, 'data_dir': data.path, 'pictures': art});
    final store = GuildStore(guild, demo: true);
    await store.init();
    final garden = store.servers.firstWhere((s) => s['name'] == 'Plot Twist')['id'] as String;
    if (!ios) {
      // Google Play's pictures are shorter: two events whole, not a third
      // one cut in half.
      for (final e in await guild.call('events', {'server': garden}) as List) {
        if (e['name'] == 'Seed Swap') await guild.call('cancel_event', {'server': garden, 'id': e['id'], 'delete': true});
      }
    }
    await store.setCustomStatus('where are my gloves', '🧤', null);
    await store.setPresence(share: true, state: 'online');

    final nav = GlobalKey<NavigatorState>(), film = GlobalKey();
    await tester.pumpWidget(RepaintBoundary(
      key: film,
      child: ListenableBuilder(
        listenable: _look,
        builder: (_, __) => MaterialApp(debugShowCheckedModeBanner: false, navigatorKey: nav, theme: buildTheme(), home: HomeScreen(store: store)),
      ),
    ));
    BuildContext context() => tester.element(find.byType(HomeScreen));
    TraysState trays() => tester.state<TraysState>(find.byType(Trays));

    Future<void> settle([int ms = 1500]) => Future<void>.delayed(Duration(milliseconds: ms));
    Future<void> until(bool Function() ok, String what) async {
      for (var i = 0; i < 120 && !ok(); i++) {
        await settle(100);
      }
      expect(ok(), isTrue, reason: what);
    }

    Json channel(String name) => store.allChannels.firstWhere((c) => c['name'] == name);
    String person(String name) => store.memberList.firstWhere((m) => m['name'] == name)['aci'] as String;
    /// At its newest message, with nothing new in it.
    Future<void> open(String name) async {
      await store.markReadIn(channel(name)['group'] as String);
      await store.selectChannel(channel(name));
      trays().closeDrawer();
      await settle();
    }

    Future<void> toGarden() async {
      nav.currentState!.popUntil((r) => r.isFirst);
      await settle(700);
      if (store.serverId != garden) await store.selectServer(garden);
      await open('general');
    }

    /// [now]: as it is this moment, in the middle of something moving.
    Future<void> shoot(String name, {bool now = false}) async {
      if (!now) {
        await settle(300);
        await tester.pump();
      }
      // Not the whole view: a test writes its name over the top of that.
      final layer = film.currentContext!.findRenderObject()!.debugLayer! as OffsetLayer;
      _develop(layer, cameras);
      final image = await layer.toImage(Offset.zero & size / dpr, pixelRatio: dpr);
      final png = await image.toByteData(format: ui.ImageByteFormat.png);
      File('$out/$name.png').writeAsBytesSync(png!.buffer.asUint8List());
      image.dispose();
      debugPrint('  $name ${size.width.round()}×${size.height.round()}');
    }

    final screens = <String, Future<void> Function()>{
      // The servers, this one's channels and who's in the voice channel.
      '1-place': () async {
        for (final n in ['Marge', 'Teo', 'Juno']) {
          await guild.call('demo_call_seat', {'group': channel('Tea Break')['group'], 'who': person(n)});
        }
        await store.peekVoice(force: true);
        trays().openDrawer();
        await settle();
        await shoot('1-place');
      },
      '2-chat': () => shoot('2-chat'),
      '3-voice': () async {
        final tea = channel('Tea Break');
        final (marge, teo, juno) = (person('Marge'), person('Teo'), person('Juno'));
        unawaited(joinGroupCall(context(), store, tea['group'] as String, 'Tea Break'));
        await until(() => store.calls.groupPhase == 'joined', 'joined the call');
        // Anyone else the demo's call has.
        for (final m in store.memberList.where((m) => ![marge, teo, juno, store.me].contains(m['aci']))) {
          await guild.call('call_remove', {'aci': m['aci'], 'block': false});
        }
        for (final (who, muted) in [(marge, false), (teo, false), (juno, true)]) {
          await guild.call('demo_call_join_by', {'who': who, 'muted': muted});
          await guild.call('demo_call_video_by', {'who': who, 'video': true});
        }
        await store.calls.toggleCamera();
        await guild.call('demo_call_speaking', {'who': marge, 'on': true});
        await until(() => store.calls.speaking.contains(marge), 'Marge talks');
        await settle(2500);
        // A reaction floats up wherever it likes: one that's clear of the
        // faces and the names.
        for (var i = 0; ; i++) {
          expect(i, lessThan(90), reason: 'a reaction beside the faces');
          await guild.call('demo_call_react_by', {'who': teo, 'value': '😂'});
          final gone = DateTime.now().add(const Duration(milliseconds: 3400));
          var clear = false;
          while (!clear && DateTime.now().isBefore(gone)) {
            await settle(30);
            clear = _clear(tester);
          }
          if (clear) break;
        }
        await shoot('3-voice', now: true);
        await store.calls.hangup();
      },
      '4-roles': () async {
        // What's left of the chat beside it: its lines are short, so none is
        // cut in half. And Google Play's list ends between two roles.
        await open('whats-eating-my-beans');
        if (!ios) tester.view.padding = FakeViewPadding(top: insets.top, bottom: 28 * dpr);
        trays().openEndDrawer();
        await settle();
        await shoot('4-roles');
        tester.view.padding = insets;
        trays().closeEndDrawer();
      },
      '5-map': () async {
        unawaited(showFriendMap(context(), store));
        await settle(6000);
        await shoot('5-map');
      },
      '6-events': () async {
        unawaited(showEvents(context(), store));
        await settle();
        await shoot('6-events');
      },
      // One chat in several looks: pictures.py puts bands of them under each
      // other, parted between two messages. A look is a theme and a
      // wallpaper, the app's or a photo we drew. As cards, off from "Match
      // wallpaper to theme": in a picture this small they show it best.
      '7-looks': () async {
        await open('whats-eating-my-beans');
        // An iPhone's list starts with a whole message.
        if (ios) tester.view.padding = FakeViewPadding(top: insets.top, bottom: 2 * dpr);
        final place = 'chat:${channel('whats-eating-my-beans')['group']}';
        final parted = <String, Map<String, double>>{};
        for (final (theme, paper) in [('dark', 'aqua'), ('light', 'evening')]) {
          if (paper == 'evening') {
            await guild.call('set_wallpaper_photo', {'place': place, 'path': '$art/photos/$paper.png', 'width': size.width.round(), 'height': size.height.round()});
          } else {
            await guild.call('set_wallpaper', {'place': place, 'paper': {'kind': 'preset', 'id': paper}});
          }
          await guild.call('set_wallpaper_switch', {'place': place, 'which': 'dim', 'on': false});
          Appearance.instance.choose(theme);
          _look.value++;
          await settle(2500);
          await shoot('7-looks-$theme-$paper');
          // The middle of the gap over each message's card.
          parted['$theme-$paper'] = {
            for (final said in ['what does it look like', 'slugs. bring a torch'])
              if (find.textContaining(said, findRichText: true).evaluate().firstOrNull case final it?)
                said: ((it.renderObject! as RenderBox).localToGlobal(Offset.zero).dy - 40) * dpr
          };
        }
        tester.view.padding = insets;
        File('$out/7-looks.json').writeAsStringSync(jsonEncode(parted));
        Appearance.instance.choose('nested');
        _look.value++;
      },
      '8-private': () async {
        await store.openDm(person('Marge'));
        await settle();
        await shoot('8-private');
      },
    };
    for (final name in need('SG_LISTING_WHAT').split(',')) {
      await toGarden();
      await screens[name]!();
    }
    await toGarden();
    await tester.pumpWidget(const SizedBox());
    await guild.stop();
    // A test may not leave it changed.
    debugDefaultTargetPlatformOverride = null;
  });
}

/// Whether a reaction is on screen and over nobody's face or name.
bool _clear(WidgetTester tester) {
  final up = [
    for (final e in find.descendant(of: find.byType(ReactionLayer), matching: find.byType(EmojiText)).evaluate())
      tester.getRect(find.byElementPredicate((x) => x == e))
  ];
  if (up.isEmpty) return false;
  final it = up.reduce((a, b) => a.expandToInclude(b));
  final tiles = [for (final e in find.byType(VideoView).evaluate()) tester.getRect(find.byElementPredicate((x) => x == e))];
  return tiles.any((t) => t.overlaps(it)) &&
      !tiles.any((t) =>
          Rect.fromLTRB(t.left + t.width * 0.2, t.top, t.right - t.width * 0.2, t.bottom).overlaps(it) ||
          Rect.fromLTRB(t.left, t.bottom - 34, t.right, t.bottom).overlaps(it));
}

/// Changed: the whole app in another theme.
final _look = ValueNotifier(0);

/// A test draws text in squares; these are what a phone has.
Future<void> _fonts(bool ios) async {
  final dir = need('SG_LISTING_FONTS');
  Future<void> load(String family, Iterable<String> files) async {
    final l = FontLoader(family);
    for (final f in files) {
      l.addFont(File(f).readAsBytes().then(ByteData.sublistView));
    }
    await l.load();
  }

  final roboto = [for (final w in ['Regular', 'Italic', 'Medium', 'Bold', 'BoldItalic', 'Black']) '$dir/Roboto-$w.ttf'];
  await load('Roboto', roboto);
  mapTypeface = ios ? 'CupertinoSystemText' : 'Roboto';
  await load('MaterialIcons', ['$dir/MaterialIcons-Regular.otf']);
  if (ios) {
    for (final f in ['CupertinoSystemText', 'CupertinoSystemDisplay', '.AppleSystemUIFont']) {
      await load(f, ['/System/Library/Fonts/SFNS.ttf']);
    }
  }
}

/// What each camera in the call sees: `cameras/<name>.png`. The calls
/// plugin isn't here, so its textures are ours: an id for each picture.
Future<Map<int, ui.Image>> _cameras(String art, TestWidgetsFlutterBinding binding) async {
  final pictures = <String, ui.Image>{};
  for (final f in Directory('$art/cameras').listSync().whereType<File>()) {
    final codec = await ui.instantiateImageCodec(await f.readAsBytes());
    pictures[f.uri.pathSegments.last.split('.').first] = (await codec.getNextFrame()).image;
  }
  final shown = <int, ui.Image>{};
  const events = EventChannel('signal_guilds/calls/events');
  MockStreamHandlerEventSink? tell;
  final messenger = binding.defaultBinaryMessenger;
  messenger.setMockStreamHandler(events, MockStreamHandler.inline(onListen: (_, sink) {
    tell = sink;
  }));
  messenger.setMockMethodCallHandler(const MethodChannel('signal_guilds/calls'), (call) async {
    switch (call.method) {
      case 'videoTexture':
        final a = (call.arguments as Map).cast<String, Object?>();
        final pattern = a['pattern'] is String ? jsonDecode(a['pattern']! as String) as Map<String, dynamic> : const <String, dynamic>{};
        final picture = pictures[a['source'] == 'local' ? 'Robin' : pattern['label']];
        if (picture == null) return null;
        final id = shown.length + 1;
        shown[id] = picture;
        Timer(const Duration(milliseconds: 100), () => tell?.success(jsonEncode({'type': 'video_size', 'texture': id, 'width': picture.width, 'height': picture.height})));
        return id;
      case 'available' || 'video' || 'micPermission' || 'cameraPermission' || 'flipCamera':
        return true;
      default:
        return null;
    }
  });
  return shown;
}

/// Textures are drawn by a phone's compositor, which isn't here: put each
/// one's picture where it goes, under what the app draws over it.
void _develop(ContainerLayer layer, Map<int, ui.Image> cameras) {
  final children = <Layer>[];
  for (var c = layer.firstChild; c != null; c = c.nextSibling) {
    children.add(c);
  }
  if (children.any((c) => c is TextureLayer && cameras.containsKey(c.textureId))) {
    final held = [for (final c in children) LayerHandle<Layer>(c)];
    layer.removeAllChildren();
    for (final c in children) {
      if (c is TextureLayer && cameras[c.textureId] != null) {
        final rec = ui.PictureRecorder();
        paintImage(canvas: Canvas(rec), rect: c.rect, image: cameras[c.textureId]!, fit: BoxFit.cover, filterQuality: FilterQuality.high);
        layer.append(PictureLayer(c.rect)..picture = rec.endRecording());
      } else {
        layer.append(c);
      }
    }
    for (final h in held) {
      h.layer = null;
    }
  }
  for (final c in children.whereType<ContainerLayer>()) {
    _develop(c, cameras);
  }
}
