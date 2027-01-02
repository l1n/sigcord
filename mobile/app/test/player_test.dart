// Videos and GIFs (player.dart): a GIF loops in the chat while it's on
// screen, at most a few at once, still with ▶ under Reduce Motion; a video
// shows its first frame and length, and plays full screen in the viewer
// with play/pause, the time, a seek bar and mute; the player goes when its
// video does. The native player and the core aren't loaded under `flutter
// test`, so the player channel and the store are fakes.
import 'dart:convert';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/attachments.dart';
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/player.dart';
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';

import 'screen_reader.dart';

/// A 1×1 PNG.
final png = base64Decode('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==');

class _Guild extends Fake implements Guild {
  final asked = <Json>[];
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    if (method != 'play_file') return null;
    final a = params['attachment'] as Json;
    asked.add(a);
    return '/data/play/${a['id']}.mp4';
  }
}

class _Store extends Fake implements GuildStore {
  _Store(this.guild);
  @override
  final Guild guild;
  @override
  List<Json> messages = [];
  final shared = <Json>[];
  @override
  Future<void> openAttachment(Json a, {bool share = false}) async => shared.add(a);
}

/// The native player: what it was asked, and a video 4 s long that's
/// 1.2 s in.
class _Native {
  final calls = <MethodCall>[];
  var next = 0;
  bool playing = true;

  void install() => TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger.setMockMethodCallHandler(NativePlayer.channel, (c) async {
        calls.add(c);
        switch (c.method) {
          case 'probe':
            return {'png': png, 'width': 480, 'height': 270, 'duration_ms': 4000};
          case 'create':
            playing = (c.arguments as Map)['play'] == true;
            return ++next;
          case 'state':
            return {'ready': true, 'failed': false, 'playing': playing, 'ended': false, 'muted': false, 'position_ms': 1200, 'duration_ms': 4000};
          case 'play':
            playing = true;
            return null;
          case 'pause':
            playing = false;
            return null;
        }
        return null;
      });

  List<Map> of(String method) => [for (final c in calls) if (c.method == method) c.arguments as Map];
}

// With the kind core gives them (media::kind).
Json _gif(String id) => {'id': id, 'content_type': 'video/mp4', 'size': 21396, 'gif': true, 'width': 240, 'height': 240, 'kind': 'gif'};
Json _video(String id) => {'id': id, 'content_type': 'video/mp4', 'size': 66174, 'file_name': 'owl-flight.mp4', 'kind': 'video'};

Widget _chat(GuildStore store, List<Json> atts, {bool still = false}) => MaterialApp(
      theme: buildTheme(),
      home: Builder(
        builder: (context) => MediaQuery(
          data: MediaQuery.of(context).copyWith(disableAnimations: still),
          child: Scaffold(
            body: ListView(children: [for (final a in atts) AttachmentView(store: store, a: a)]),
          ),
        ),
      ),
    );

/// Let the fakes answer and the GIF hub look (every 250 ms).
Future<void> _settle(WidgetTester tester) async {
  for (var i = 0; i < 6; i++) {
    await tester.pump(const Duration(milliseconds: 100));
  }
}

void main() {
  late _Native native;
  late _Store store;
  setUp(() {
    Videos.forget();
    native = _Native()..install();
    store = _Store(_Guild());
    GifHub.max = 3;
  });
  tearDown(() => TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger.setMockMethodCallHandler(NativePlayer.channel, null));

  test('what plays, and how its time reads', () {
    // What plays is what core's kind says: never by the file's name.
    expect(playsHere(_video('v')), isTrue);
    expect(playsHere(_gif('g')), isTrue);
    expect(playsHere({'id': 'x', 'content_type': 'image/gif', 'kind': 'picture'}), isFalse);
    expect(playsHere({'id': 'x', 'content_type': 'application/x-sh', 'file_name': 'x.mp4', 'kind': 'file'}), isFalse);
    expect(playsHere({'id': 'sending:1', 'content_type': 'video/mp4', 'kind': 'video'}), isFalse, reason: 'ours, still sending');
    expect(playsHere({'id': 'x', 'content_type': 'audio/mp4', 'voice': true, 'kind': 'voice'}), isFalse);
    expect(timeLine(const Duration(milliseconds: 1200), const Duration(seconds: 4)), '0:01 / 0:04');
    expect(timeLine(const Duration(seconds: 9), const Duration(seconds: 4)), '0:04 / 0:04');
  });

  test('GIFs on screen play, those already playing first, within the budget', () {
    ({String key, bool onScreen, bool willing, bool playing}) g(String k, {bool on = true, bool willing = true, bool playing = false}) =>
        (key: k, onScreen: on, willing: willing, playing: playing);
    expect(planGifs([g('a'), g('b'), g('c', on: false), g('d')], 2), {'a', 'b'});
    expect(planGifs([g('a'), g('b'), g('d', playing: true)], 2), {'d', 'a'});
    // Not ready yet, or held still under Reduce Motion.
    expect(planGifs([g('a', willing: false), g('b')], 2), {'b'});
  });

  testWidgets('a GIF loops in the chat, muted, and lets its player go', (tester) async {
    await tester.pumpWidget(_chat(store, [_gif('g1')]));
    await _settle(tester);
    expect(find.text('GIF'), findsOneWidget);
    expect(find.bySemanticsLabel(RegExp('GIF')), findsOneWidget);
    expect(find.bySemanticsLabel('GIF'), findsOneWidget, reason: 'and once');
    final made = native.of('create');
    expect(made, hasLength(1));
    expect(made.single, {'path': '/data/play/g1.mp4', 'loop': true, 'muted': true, 'play': true});
    expect(find.byType(Texture), findsOneWidget);
    expect(GifHub.instance.playing, 1);
    await tester.pumpWidget(const SizedBox());
    expect(native.of('release'), [
      {'id': 1}
    ]);
  });

  testWidgets('at most a few GIFs play at once', (tester) async {
    GifHub.max = 2;
    await tester.binding.setSurfaceSize(const Size(800, 3000));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    await tester.pumpWidget(_chat(store, [for (var i = 0; i < 5; i++) _gif('g$i')]));
    await _settle(tester);
    expect(native.of('create'), hasLength(2));
    expect(GifHub.instance.playing, 2);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('under Reduce Motion a GIF holds still until tapped', (tester) async {
    await tester.pumpWidget(_chat(store, [_gif('g1')], still: true));
    await _settle(tester);
    expect(find.byKey(const ValueKey('gif-play')), findsOneWidget);
    expect(native.of('create'), isEmpty);
    await tester.tap(find.byKey(const ValueKey('gif-play')));
    await _settle(tester);
    expect(find.byKey(const ValueKey('gif-play')), findsNothing);
    expect(native.of('create'), hasLength(1));
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('a video shows its first frame and length, and plays full screen with controls', (tester) async {
    await tester.pumpWidget(_chat(store, [_video('v1')]));
    await _settle(tester);
    // Its length, from the file; no player yet.
    expect(find.text('0:04'), findsOneWidget);
    expect(find.bySemanticsLabel(RegExp(r'^Video .*, 0:04$')), findsOneWidget, reason: 'said once');
    expect(wrong(tester), isEmpty, reason: 'one button, not one inside another');
    expect(native.of('create'), isEmpty);
    await tester.tap(find.byKey(const ValueKey('video-v1')));
    await _settle(tester);
    // Full screen, playing, with sound.
    expect(native.of('create').single, {'path': '/data/play/v1.mp4', 'loop': false, 'muted': false, 'play': true});
    expect(find.byKey(const ValueKey('viewer-video-controls')), findsOneWidget);
    expect(find.text('0:01 / 0:04'), findsOneWidget);
    expect(find.byKey(const ValueKey('viewer-save')), findsNothing);

    await tester.tap(find.byKey(const ValueKey('viewer-video-play')));
    await tester.pump();
    expect(native.of('pause'), hasLength(1));
    await tester.tap(find.byKey(const ValueKey('viewer-video-play')));
    await tester.pump();
    expect(native.of('play'), hasLength(1));
    await tester.tap(find.byKey(const ValueKey('viewer-video-mute')));
    await tester.pump();
    expect(native.of('mute').single, {'id': 1, 'on': true});
    // The seek bar: its middle is 2 s in.
    await tester.tap(find.byKey(const ValueKey('viewer-video-seek')));
    await tester.pump();
    expect(native.of('seek').single['ms'], closeTo(2000, 150));
    // Share goes to the share sheet, from the attachment.
    await tester.tap(find.byKey(const ValueKey('viewer-share')));
    await tester.pump();
    expect(store.shared.single['id'], 'v1');

    // Closing it lets the player (and its sound) go.
    await tester.tap(find.byKey(const ValueKey('viewer-close')));
    await _settle(tester);
    expect(native.of('release'), [
      {'id': 1}
    ]);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('the app going to the background pauses the video', (tester) async {
    await tester.pumpWidget(_chat(store, [_video('v1')]));
    await _settle(tester);
    await tester.tap(find.byKey(const ValueKey('video-v1')));
    await _settle(tester);
    expect(native.of('pause'), isEmpty);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
    await tester.pump();
    expect(native.of('pause'), isNotEmpty);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await tester.pumpWidget(const SizedBox());
  });

  // On a narrow phone with large text the line wraps: under the picture's
  // middle, not from its left.
  testWidgets('a video that can’t play says so in the middle', (tester) async {
    await tester.pumpWidget(MaterialApp(
        home: Scaffold(body: Center(child: SizedBox(width: 200, height: 400, child: VideoStage(file: () async => null, active: true))))));
    await _settle(tester);
    final words = tester.renderObject<RenderParagraph>(find.descendant(of: find.byKey(const ValueKey('viewer-video-failed')), matching: find.byType(RichText)));
    final lines = words.getBoxesForSelection(TextSelection(baseOffset: 0, extentOffset: words.text.toPlainText().length));
    expect(lines.length, greaterThan(1));
    for (final l in lines) {
      expect((l.left + l.right) / 2, closeTo(words.size.width / 2, 8), reason: '$l');
    }
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('a video the core can’t give us is a file', (tester) async {
    final s = _Store(_NoFiles());
    await tester.pumpWidget(_chat(s, [_video('v1')]));
    await _settle(tester);
    expect(find.text('owl-flight.mp4'), findsOneWidget);
    expect(native.of('create'), isEmpty);
    await tester.pumpWidget(const SizedBox());
  });
}

class _NoFiles extends Fake implements Guild {
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async => throw Exception('offline');
}
