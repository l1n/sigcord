// A walk through the app on core's demo, drawn to files
// (docs/design/edit-loop.md, One phone picture). shots.dart runs it, and
// test/phone_shots_test.dart tries it.

import 'dart:async';
import 'dart:io';
import 'dart:math' as math;
import 'dart:ui' as ui;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/foundation.dart' show debugDefaultTargetPlatformOverride;
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/app_lock.dart';
import 'package:signal_guilds/appearance.dart';
import 'package:signal_guilds/calls.dart' show NativeCalls;
import 'package:signal_guilds/emoji.dart';
import 'package:signal_guilds/friend_map.dart' show FriendMapHub;
import 'package:signal_guilds/home.dart';
import 'package:signal_guilds/language.dart';
import 'package:signal_guilds/map_names.dart' show mapTypeface;
import 'package:signal_guilds/native.dart';
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/store.dart';
import 'package:signal_guilds/theme.dart';

/// A step that can't be done, and why.
class Lost implements Exception {
  Lost(this.why);
  final String why;
  @override
  String toString() => why;
}

class Walk {
  Walk(this.tester, this.asked, this.state);
  final WidgetTester tester;
  final Map<String, dynamic> asked, state;
  late final Guild guild;
  final film = GlobalKey();

  double get dpr => (asked['dpr'] as num).toDouble();
  Size get size => Size((asked['width'] as num).toDouble(), (asked['height'] as num).toDouble());
  bool get ios => asked['ios'] == true;

  Future<void> go() async {
    final view = tester.view
      ..physicalSize = size * dpr
      ..devicePixelRatio = dpr;
    final insets = FakeViewPadding(top: (ios ? 59 : 40) * dpr, bottom: (ios ? 34 : 24) * dpr);
    view
      ..padding = insets
      ..viewPadding = insets;
    tester.platformDispatcher
      ..textScaleFactorTestValue = (asked['text'] as num).toDouble()
      ..platformBrightnessTestValue = Brightness.dark;
    debugDefaultTargetPlatformOverride = ios ? TargetPlatform.iOS : TargetPlatform.android;
    debugDisableShadows = false;
    final reading = tester.ensureSemantics();
    final data = Directory.systemTemp.createTempSync('sg-shot');
    GuildStore? store;
    try {
      await tester.runAsync(() async {
        await _fonts(ios);
        await Twemoji.load();
      });
      NativeCalls.quiet = true;
      _plugins();
      Pure.chooseLanguage(data.path, asked['lang'] as String, const ['en-US']);
      AppLanguage.instance.load(data.path);
      Appearance.instance.load(null);
      Appearance.instance.choose(asked['theme'] as String);
      store = await tester.runAsync(() async {
        guild = await Guild.start({'mode': 'demo', 'live': false, 'still': true, 'data_dir': data.path});
        final s = GuildStore(guild, demo: true);
        await s.init();
        return s;
      });
      AppLock.instance
        ..start(data.path)
        ..account.value = store;
      // For as long as the app runs, and a test may leave no timer: in the
      // real time's zone it's none of the test's.
      Zone.root.run(() => FriendMapHub.start(store!));
      await tester.pumpWidget(RepaintBoundary(
        key: film,
        child: Builder(
          builder: (context) => MaterialApp(
            debugShowCheckedModeBanner: false,
            theme: _theme(MediaQuery.textScalerOf(context)),
            themeAnimationDuration: Duration.zero,
            home: HomeScreen(store: store!),
          ),
        ),
      ));
      await settle('the demo to open');
      for (final (i, step) in (state['steps'] as List).cast<List<dynamic>>().indexed) {
        final verb = step[0] as String, rest = step[1] as String;
        try {
          await _do(verb, rest);
        } on Lost catch (e) {
          await _shoot('${state['name']}-failed');
          fail('${state['name']}, step ${i + 1}, $verb $rest: $e. On screen:\n${_seen()}');
        }
      }
      await _shoot(state['name'] as String);
    } finally {
      reading.dispose();
      await tester.pumpWidget(const SizedBox());
      AppLock.instance.account.value = null;
      store?.dispose();
      await tester.runAsync(guild.stop);
      // What still waits for a later moment.
      await tester.pump(const Duration(days: 1));
      tester.platformDispatcher.clearAllTestValues();
      view.reset();
      debugDefaultTargetPlatformOverride = null;
      debugDisableShadows = true;
      data.deleteSync(recursive: true);
    }
  }

  /// The app's own, and what its Roboto has no letter for (some of en-XA's)
  /// from another font, as a phone does by itself.
  ThemeData _theme(TextScaler text) {
    final t = buildTheme(null, text);
    return t.copyWith(
      textTheme: t.textTheme.apply(fontFamilyFallback: const ['fallback']),
      primaryTextTheme: t.primaryTextTheme.apply(fontFamilyFallback: const ['fallback']),
    );
  }

  /// The native half of calls isn't here: it says yes to everything, and its
  /// cameras see nothing.
  void _plugins() {
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(const MethodChannel('signal_guilds/calls'), (call) async {
      return switch (call.method) { 'available' || 'video' || 'micPermission' || 'cameraPermission' || 'flipCamera' => true, _ => null };
    });
  }

  /// Until nothing more is to come: core has answered what it was asked, no
  /// picture is being read, and no frame is due. The app's clock is the
  /// test's: its animations and waits run on at once, and only work takes
  /// time. What never stops moving (a spinner, a sticker) is seen three
  /// seconds on.
  Future<void> settle(String what) async {
    final waited = Stopwatch()..start();
    var calm = 0, moving = 0;
    while (calm < 3) {
      final busy = [...guild.unanswered, if (imageCache.pendingImageCount > 0) '${imageCache.pendingImageCount} pictures'];
      if (waited.elapsed > const Duration(seconds: 20)) {
        if (busy.isNotEmpty) throw Lost('waited 20 s for $what: ${busy.join(', ')}');
        break;
      }
      await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 2)));
      await tester.pump(const Duration(milliseconds: 100));
      if (busy.isNotEmpty) {
        calm = 0;
      } else if (!tester.binding.hasScheduledFrame || ++moving > 30) {
        calm++;
      } else {
        calm = 0;
      }
    }
  }

  Future<void> _do(String verb, String rest) async {
    switch (verb) {
      case 'tap' || 'hold':
        final m = RegExp(r'^(?:(\d) )?(.*)$').firstMatch(rest)!;
        final at = _find(m[2]!, int.parse(m[1] ?? '1')) ?? (throw Lost('no "${m[2]}"'));
        if (verb == 'tap') {
          await tester.tapAt(at);
        } else {
          final g = await tester.startGesture(at);
          await tester.pump(const Duration(milliseconds: 900));
          await g.up();
        }
      case 'wait':
        if (_find(rest) == null) throw Lost('no "$rest"');
      case 'gone':
        if (_find(rest) != null) throw Lost('still "$rest"');
      case 'find':
        String? last;
        while (_find(rest) == null) {
          final now = _seen();
          if (now == last) throw Lost('no "$rest" down to the end');
          last = now;
          await _swipe(0.5, 0.75, 0.5, 0.35);
        }
      case 'shot':
        await _shoot(rest);
      case 'back':
        // As Android sends it.
        final pop = SystemChannels.navigation.codec.encodeMethodCall(const MethodCall('popRoute'));
        await tester.binding.defaultBinaryMessenger.handlePlatformMessage(SystemChannels.navigation.name, pop, (_) {});
      case 'down' || 'up':
        for (var i = 0; i < (int.tryParse(rest) ?? 1); i++) {
          verb == 'down' ? await _swipe(0.5, 0.75, 0.5, 0.25) : await _swipe(0.5, 0.35, 0.5, 0.85);
        }
      case 'left':
        await _swipe(0.85, 0.5, 0.15, 0.5);
      case 'right':
        await _swipe(0.15, 0.5, 0.85, 0.5);
      case 'type':
        if (!tester.testTextInput.hasAnyClients) throw Lost('no field has the cursor');
        tester.testTextInput.enterText(rest);
      case 'dump':
        debugPrint(_seen());
      default:
        throw Lost('only an emulator can do that');
    }
    await settle('"$verb $rest"');
  }

  Future<void> _swipe(double x1, double y1, double x2, double y2) async {
    await tester.timedDragFrom(Offset(size.width * x1, size.height * y1), Offset(size.width * (x2 - x1), size.height * (y2 - y1)), const Duration(milliseconds: 500));
    await settle('a swipe');
  }

  /// What a screen reader has, and where to touch it: the words walk.py
  /// reads from Android are made from the same.
  List<(Offset, String)> _labels() {
    final out = <(Offset, String)>[];
    // Gives back where the labels in [node] are.
    List<Rect> visit(SemanticsNode node, Matrix4 to) {
      final here = node.transform == null ? to : to.multiplied(node.transform!);
      if (node.isInvisible || node.flagsCollection.isHidden) return const [];
      final d = node.getSemanticsData();
      final words = [d.value, d.label, d.hint, d.tooltip].where((s) => s.isNotEmpty).join(', ').replaceAll('\n', ' | ');
      final r = MatrixUtils.transformRect(here, node.rect);
      final seen = (Offset.zero & size).intersect(Rect.fromLTRB(r.left / dpr, r.top / dpr, r.right / dpr, r.bottom / dpr));
      final mine = (words.isNotEmpty || d.flagsCollection.isTextField) && seen.width > 0 && seen.height > 0;
      final at = out.length;
      if (mine) out.add((seen.center, words.isEmpty ? '(text field)' : words));
      final inside = [for (final child in node.debugListChildrenInOrder(DebugSemanticsDumpOrder.traversalOrder)) ...visit(child, here)];
      if (!mine) return inside;
      // A voice channel's people are in its row, and over its middle: then
      // its first line.
      if (inside.any((c) => c.contains(seen.center))) out[at] = (Offset(seen.center.dx, seen.top + math.min(20, seen.height / 2)), out[at].$2);
      return [seen];
    }

    void owner(PipelineOwner o) {
      final root = o.semanticsOwner?.rootSemanticsNode;
      if (root != null) visit(root, Matrix4.identity());
      o.visitChildren(owner);
    }

    owner(tester.binding.rootPipelineOwner);
    return out;
  }

  /// As walk.py's: whole labels first, then first lines, then parts.
  Offset? _find(String words, [int nth = 1]) {
    final w = plain(words), all = _labels();
    final hits = <(int, int)>[
      for (final (i, (_, l)) in all.indexed)
        if (plain(l).contains(w)) (plain(l) == w ? 0 : plain(l.split(' | ').first) == w ? 1 : 2, i),
    ]..sort((a, b) => a.$1 != b.$1 ? a.$1 - b.$1 : a.$2 - b.$2);
    return hits.length < nth ? null : all[hits[nth - 1].$2].$1;
  }

  String _seen() => _labels().map((l) => '    ${l.$1.dx.round()},${l.$1.dy.round()}  ${l.$2.length > 150 ? l.$2.substring(0, 150) : l.$2}').join('\n');

  Future<void> _shoot(String name) => tester.runAsync(() async {
        final image = await (film.currentContext!.findRenderObject()! as RenderRepaintBoundary).toImage(pixelRatio: dpr);
        final png = await image.toByteData(format: ui.ImageByteFormat.png);
        File('${asked['out']}/$name.png').writeAsBytesSync(png!.buffer.asUint8List());
        image.dispose();
        debugPrint('saved ${asked['out']}/$name.png');
      });
}

/// Words without capitals, accents, brackets, or the vowels en-XA says
/// twice: the same for English and its made-up twin (made_up.rs, and
/// walk.py's `plain`).
String plain(String words) {
  // (Two of its capitals have other small letters than its own.)
  const made = 'åƀçðéƒĝĥîĵķļɱñöþǫŕšţûṽŵẋýž’ɓṁ', bare = "abcdefghijklmnopqrstuvwxyz'bm";
  final s = words.toLowerCase().split('').map((c) => made.contains(c) ? bare[made.indexOf(c)] : c).join();
  return s.replaceAll(RegExp(r'[\[\]~]'), '').replaceAll(RegExp(r'\s+'), ' ').replaceAllMapped(RegExp(r'([aeiou])\1+'), (m) => m[1]!).trim();
}

bool _loaded = false;

/// A test draws text in squares; these are what a phone has.
Future<void> _fonts(bool ios) async {
  if (_loaded) return;
  _loaded = true;
  final dir = '${Platform.environment['FLUTTER_ROOT']}/bin/cache/artifacts/material_fonts';
  Future<void> load(String family, Iterable<String> files) async {
    final l = FontLoader(family);
    for (final f in files) {
      l.addFont(File(f).readAsBytes().then(ByteData.sublistView));
    }
    await l.load();
  }

  await load('Roboto', [for (final w in ['Regular', 'Italic', 'Medium', 'Bold', 'BoldItalic', 'Black']) '$dir/Roboto-$w.ttf']);
  mapTypeface = ios ? 'CupertinoSystemText' : 'Roboto';
  await load('MaterialIcons', ['$dir/MaterialIcons-Regular.otf']);
  const apple = '/System/Library/Fonts/SFNS.ttf';
  if (!File(apple).existsSync()) return;
  for (final f in ['fallback', if (ios) ...['CupertinoSystemText', 'CupertinoSystemDisplay', '.AppleSystemUIFont']]) {
    await load(f, [apple]);
  }
}
