// The chat holds still as it changes (jump.dart's keyed rows, steady.dart):
// a picture in view is there in every frame, in its place, drawn by the
// same widget, while messages come in (one, or more than the list lays
// out), go, or load above, at the newest end and scrolled up; and what has
// loaded before is drawn in the first frame, in the box it had. Real
// message tiles in the real list; the store is a fake that keeps its loads
// as the app's does.
import 'dart:async';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart' show listEquals;
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/attachments.dart' show AttachmentView;
import 'package:signal_guilds/dms.dart' show PersonAvatar;
import 'package:signal_guilds/forum.dart' show MediaCover;
import 'package:signal_guilds/held_rows.dart';
import 'package:signal_guilds/jump.dart';
import 'package:signal_guilds/messages.dart' show MessageTile, PackImage;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/player.dart' show NativePlayer, Videos;
import 'package:signal_guilds/rich.dart' show LinkPreviewCard;
import 'package:signal_guilds/steady.dart' show PictureSizes;
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';
import 'package:signal_guilds/webhook_avatar.dart';

import 'pump_until.dart';

class _Guild extends Fake implements Guild {
  _Guild(this.film);

  /// Every video's file; '': each its own, by id.
  final String film;
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async =>
      method != 'play_file' ? null : (film.isEmpty ? '/data/${(params['attachment'] as Json)['id']}.mp4' : film);
}

/// Loads by id, kept as the app's store keeps them; [give] brings the bytes.
class _Store extends Fake implements GuildStore {
  _Store([String film = '']) : guild = _Guild(film);
  final _loads = <String, Completer<Uint8List?>>{};
  Completer<Uint8List?> _load(String id) => _loads.putIfAbsent(id, Completer.new);
  void give(String id, Uint8List? b) => _load(id).complete(b);

  @override
  final Guild guild;
  @override
  Json? channel = {'group': 'g', 'kind': 'text', 'can_react': true, 'can_send': true};
  @override
  int? actionsFor;
  @override
  List<Json> emoji = [];
  @override
  bool filesUnreachable = false;
  @override
  bool get isHome => true;
  @override
  DateTime? get timedOutUntil => null;
  @override
  List<Json> get memberList => const [];
  @override
  List<Json>? segmentsOf(String text) => null;
  @override
  List<Json> attachmentsOf(Json msg) => ((msg['attachments'] as List?) ?? const []).cast<Json>();
  @override
  Future<Uint8List?> attachmentBytes(Json a) => _load(a['id'] as String).future;
  @override
  Future<Uint8List?> image(String packId, String packKey, int stickerId) => _load('$packId:$stickerId').future;
  @override
  Future<File> localFile(Json a) async => File('/data/${a['id']}.m4a');
  final _nobody = Future<Uint8List?>.value();
  @override
  Future<Uint8List?> avatarOf(String aci) => aci.length < 36 ? _nobody : _load(aci).future;
  @override
  bool can(String p) => false;
}

/// A PNG of [w] × [h].
Future<Uint8List> png(WidgetTester tester, int w, int h, [Color color = Colors.teal]) async => (await tester.runAsync(() async {
      final rec = ui.PictureRecorder();
      Canvas(rec).drawRect(Rect.fromLTWH(0, 0, w.toDouble(), h.toDouble()), Paint()..color = color);
      final image = await rec.endRecording().toImage(w, h);
      return (await image.toByteData(format: ui.ImageByteFormat.png))!.buffer.asUint8List();
    }))!;

const _base = 1765800000000;

/// Message [i]; with [picture], one of that size, which its sender said
/// unless [unsaid].
Json msg(int i, {Size? picture, bool unsaid = false, String? text, bool spoiler = false}) => {
      'group': 'g',
      'author': 'a${i % 3}',
      'author_name': 'Person ${i % 3}',
      'author_color': null,
      'sent_at': _base + i,
      'spans': [
        {
          'segment': {'t': 'text', 'text': text ?? 'message $i'},
          if (spoiler) 'style': {'spoiler': true},
        }
      ],
      'reactions': const <Json>[],
      'attachments': [
        if (picture != null)
          {
            'id': 'pic$i',
            'content_type': 'image/png',
            'file_name': 'pic$i.png',
            'size': 5000,
            'kind': 'picture',
            if (!unsaid) 'width': picture.width.round(),
            if (!unsaid) 'height': picture.height.round(),
          },
      ],
    };

/// Every third message a picture, of three shapes.
Size? shapeOf(int i) => i % 3 != 0 ? null : const [Size(300, 150), Size(200, 240), Size(800, 600)][i ~/ 3 % 3];

/// Message [i], a voice message.
Json voice(int i) => {
      ...msg(i),
      'spans': const <Json>[],
      'attachments': [
        {'id': 'voice$i', 'content_type': 'audio/mp4', 'size': 5000, 'kind': 'voice'}
      ],
    };

/// The phone's player: what it was asked, and a minute of voice.
class _Audio {
  _Audio(WidgetTester tester) {
    const channel = MethodChannel('signal_guilds/audio');
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(channel, (c) async {
      if (c.method != 'status') asked.add([c.method, if (c.arguments case {'path': final String p}) p].join(' '));
      if (c.method == 'play') path = (c.arguments as Map)['path'] as String;
      if (c.method == 'play') playing = true;
      if (c.method == 'pause') playing = false;
      if (playing) position += 100;
      return {'playing': playing, 'position': position, 'duration': 60000, 'path': path};
    });
    addTearDown(() => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(channel, null));
  }

  final asked = <String>[];
  String path = '';
  bool playing = false;
  int position = 0;
}

class _Chat extends StatefulWidget {
  const _Chat({required this.store, required this.initial});
  final _Store store;
  final List<Json> initial;
  @override
  State<_Chat> createState() => _ChatState();
}

class _ChatState extends State<_Chat> {
  final jumps = ChatJumps();
  late List<Json> msgs = widget.initial;
  void show(List<Json> now) => setState(() => msgs = now);

  @override
  void dispose() {
    jumps.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => MaterialApp(
        debugShowCheckedModeBanner: false,
        theme: buildTheme(),
        home: Scaffold(
          body: JumpList(
            jumps: jumps,
            messages: msgs,
            visit: 1,
            padding: const EdgeInsets.only(top: 12, bottom: 8),
            end: const SizedBox(height: 40, child: Text('Welcome!')),
            row: (context, i) => MessageTile(store: widget.store, msg: msgs[i], grouped: false),
          ),
        ),
      );
}

Finder tile(int i) => find.byWidgetPredicate((w) => w is MessageTile && w.msg['sent_at'] == _base + i);

/// Its row wherever the list has built it, out of view too.
Finder built(int i) => find.byWidgetPredicate((w) => w is MessageTile && w.msg['sent_at'] == _base + i, skipOffstage: false);
Finder waiting(int i) => find.descendant(of: built(i), matching: find.byType(CircularProgressIndicator, skipOffstage: false));
Finder pictureOf(int i) => find.descendant(of: tile(i), matching: find.byType(Image));

/// Message [i]'s picture is in the list, decoded.
bool drawn(WidgetTester tester, int i) {
  final raw = find.descendant(of: built(i), matching: find.byType(RawImage, skipOffstage: false)).evaluate();
  return raw.isNotEmpty && (raw.single.widget as RawImage).image != null;
}

Rect listRect(WidgetTester tester) => tester.getRect(find.byType(HeldRows));

/// A picture as it is: the widget's states that hold it, and its place.
typedef _Held = ({int i, Json msg, State row, State image, Rect at});

void main() {
  late _Store store;
  setUp(() {
    store = _Store();
    PictureSizes.forget();
    Videos.forget();
    imageCache.clear();
    imageCache.clearLiveImages();
  });

  bool attached(Json m) => (m['attachments'] as List).any((a) => (a as Json)['kind'] == 'picture');

  /// Until every picture in view is decoded and drawn.
  Future<void> pictures(WidgetTester tester) => pumpUntil(
      tester,
      () => [for (final e in find.byType(MessageTile).evaluate()) (e.widget as MessageTile).msg]
          .every((m) => !attached(m) || drawn(tester, (m['sent_at'] as int) - _base)),
      'the pictures');

  Future<void> scrollUp(WidgetTester tester, _ChatState chat, double up) async {
    chat.jumps.controller.jumpTo(up);
    await tester.pump();
    await pictures(tester);
    expect(chat.jumps.atNewest, isFalse);
  }

  /// The chat, [up] from the newest, its pictures in; those of the first
  /// [late] messages still on their way.
  Future<_ChatState> open(WidgetTester tester, List<Json> msgs, {double up = 0, int late = 0, bool decoded = true}) async {
    final made = <Size, Uint8List>{};
    for (final m in msgs) {
      final i = (m['sent_at'] as int) - _base, shape = shapeOf(i);
      if (shape == null || !attached(m) || i < late) continue;
      final bytes = made[shape] ??= await png(tester, shape.width.round(), shape.height.round());
      // Bytes of its own, so another's being decoded doesn't draw it.
      store.give('pic$i', Uint8List.fromList(bytes));
    }
    await tester.pumpWidget(_Chat(store: store, initial: msgs));
    // Not until it settles: a late one's spinner turns.
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 500));
    final chat = tester.state<_ChatState>(find.byType(_Chat));
    if (decoded) await pictures(tester);
    if (up > 0) await scrollUp(tester, chat, up);
    await tester.pump(const Duration(milliseconds: 500));
    return chat;
  }

  /// The pictures wholly in view.
  List<_Held> inView(WidgetTester tester) {
    final list = listRect(tester);
    return [
      for (final e in find.byType(MessageTile).evaluate())
        if ((e.widget as MessageTile).msg case final m when attached(m))
          if (pictureOf((m['sent_at'] as int) - _base) case final f when list.contains(tester.getRect(f).topLeft) && tester.getRect(f).bottom <= list.bottom)
            (
              i: (m['sent_at'] as int) - _base,
              msg: m,
              row: tester.state(find.ancestor(of: f, matching: find.byWidgetPredicate((w) => w.runtimeType.toString() == '_Row'))),
              image: tester.state(f),
              at: tester.getRect(f),
            ),
    ];
  }

  /// In this frame [was] is drawn, by the same widgets, [by] further down.
  void still(WidgetTester tester, List<_Held> was, String when, {double by = 0}) {
    for (final p in was) {
      final f = pictureOf(p.i);
      expect(waiting(p.i), findsNothing, reason: '$when: ${p.i} isn’t loading again');
      expect(drawn(tester, p.i), isTrue, reason: '$when: ${p.i} is drawn');
      final now = tester.getRect(f), then = p.at.translate(0, by);
      expect(now.top, moreOrLessEquals(then.top, epsilon: 0.02), reason: '$when: ${p.i}’s place');
      expect(now.size, p.at.size, reason: '$when: ${p.i}’s size');
      expect(tester.state(f), same(p.image), reason: '$when: ${p.i}’s own picture');
      expect(tester.state(find.ancestor(of: f, matching: find.byWidgetPredicate((w) => w.runtimeType.toString() == '_Row'))), same(p.row),
          reason: '$when: ${p.i}’s own row');
    }
  }

  /// The change's own frame, and those after it.
  Future<void> frames(WidgetTester tester, List<_Held> was, String when, {double Function()? by}) async {
    for (var n = 0; n < 8; n++) {
      await tester.pump(n == 0 ? null : const Duration(milliseconds: 16));
      still(tester, was, '$when, frame $n', by: by?.call() ?? 0);
    }
  }

  List<Json> chat(int from, int to) => [for (var i = from; i < to; i++) msg(i, picture: shapeOf(i))];
  double heights(WidgetTester tester, Iterable<int> of) => [for (final i in of) tester.getSize(tile(i)).height].reduce((a, b) => a + b);

  group('at the newest end, a picture in view goes up by just what came in', () {
    testWidgets('one message', (tester) async {
      final c = await open(tester, chat(0, 30));
      final was = inView(tester);
      expect(was, isNotEmpty);
      c.show([...c.msgs, msg(1000)]);
      await frames(tester, was, 'one', by: () => -heights(tester, [1000]));
      // And another, right after.
      final then = inView(tester);
      c.show([...c.msgs, msg(1001, text: 'two\nlines')]);
      await frames(tester, then, 'one more', by: () => -heights(tester, [1001]));
    });

    testWidgets('several at once', (tester) async {
      final c = await open(tester, chat(0, 30));
      final list = listRect(tester);
      c.show([...c.msgs, msg(1000), msg(1001), msg(1002)]);
      final all = inView(tester);
      await tester.pump();
      final up = heights(tester, [1000, 1001, 1002]);
      final was = [for (final p in all) if (p.at.top - up > list.top) p];
      expect(was, isNotEmpty);
      still(tester, was, 'three', by: -up);
      await frames(tester, was, 'three', by: () => -up);
    });

    testWidgets('one below it deleted for good: down by what went', (tester) async {
      final c = await open(tester, chat(0, 30));
      final was = [for (final p in inView(tester)) if (p.i < 28) p];
      expect(was, isNotEmpty);
      final gone = tester.getSize(tile(28)).height;
      c.show([for (final m in c.msgs) if (m['sent_at'] != _base + 28) m]);
      await frames(tester, was, 'deleted', by: () => gone);
    });
  });

  group('scrolled up, a picture in view stays right where it is', () {
    for (final (what, change) in <(String, List<Json> Function(List<Json>))>[
      ('one message comes in', (m) => [...m, msg(1000)]),
      ('several at once', (m) => [...m, for (var i = 1000; i < 1005; i++) msg(i)]),
      ('more at once than the list lays out', (m) => [...m, for (var i = 1000; i < 1080; i++) msg(i)]),
      ('one below it is deleted for good', (m) => [for (final x in m) if (x['sent_at'] != _base + 78) x]),
      ('a dozen below it are', (m) => m.sublist(0, 68)),
      ('older ones load above', (m) => [for (var i = -50; i < 0; i++) msg(i), ...m]),
      ('all of that at once', (m) => [for (var i = -50; i < 0; i++) msg(i), for (final x in m) if (x['sent_at'] != _base + 78) x, for (var i = 1000; i < 1080; i++) msg(i)]),
    ]) {
      testWidgets(what, (tester) async {
        final c = await open(tester, chat(0, 80), up: 3000);
        final was = inView(tester);
        expect(was, isNotEmpty);
        expect(was.every((p) => p.i < 68), isTrue, reason: 'above the ones that go');
        c.show(change(c.msgs));
        await frames(tester, was, what);
        await tester.pumpAndSettle();
        still(tester, was, '$what, settled');
        expect(tester.takeException(), isNull);
      });
    }

    testWidgets('a burst with pictures nobody said the size of, and older ones like it, as each comes in', (tester) async {
      // Near enough to the newest that the list lays the new ones out too;
      // out of view above are older ones still on their way.
      const late = 52;
      final c = await open(tester, [for (var i = 0; i < 60; i++) msg(i, picture: shapeOf(i), unsaid: i < late)], up: 100, late: late);
      final was = inView(tester);
      expect(was, isNotEmpty);
      final shapes = [const Size(300, 400), const Size(640, 90), const Size(60, 60), const Size(500, 1400)];
      c.show([...c.msgs, for (var i = 0; i < 8; i++) msg(1000 + i, picture: shapes[i % 4], unsaid: true)]);
      await frames(tester, was, 'the burst');
      expect(waiting(1000), findsOneWidget, reason: 'laid out below, loading');
      expect(waiting(51), findsOneWidget, reason: 'and above');
      for (final (i, shape) in [for (var i = 0; i < 8; i++) (1000 + i, shapes[i % 4]), for (var i = late - 1; i > 30; i--) if (shapeOf(i) != null) (i, shapeOf(i)!)]) {
        store.give('pic$i', await png(tester, shape.width.round(), shape.height.round(), Colors.orange));
        // Its bytes, then it's decoded, each in a frame of its own.
        for (var n = 0; n < 6; n++) {
          await tester.pump(const Duration(milliseconds: 16));
          still(tester, was, 'picture $i, frame $n');
          await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 5)));
        }
      }
      await pumpUntil(tester, () => !tester.any(find.byType(CircularProgressIndicator, skipOffstage: false)), 'the pictures laid out');
      still(tester, was, 'all in');
    });
  });

  // What a row holds besides its message: reused by position, the next
  // message's row had it as soon as one came in.
  group('what was done in a message stays with it as another comes in:', () {
    Finder inTile(int i, Finder what) => find.descendant(of: built(i), matching: what);

    testWidgets('a spoiler opened', (tester) async {
      final c = await open(tester, [for (var i = 0; i < 20; i++) msg(i, text: 'secret $i', spoiler: true)]);
      Finder secret(int i) => inTile(i, find.byWidgetPredicate((w) => w is RichText && w.text.toPlainText(includeSemanticsLabels: false) == 'secret $i'));
      // Hidden, its text is transparent.
      Set<int> opened() => {
            for (var i = 0; i < 20; i++)
              for (final e in secret(i).evaluate())
                if ((e.widget as RichText).text.visitChildren((s) => s.style?.color != Colors.transparent)) i
          };
      expect(opened(), isEmpty);
      await tester.tapAt(tester.getTopLeft(secret(17)) + const Offset(8, 8));
      await tester.pump();
      expect(opened(), {17});
      c.show([...c.msgs, msg(1000)]);
      await tester.pump();
      expect(opened(), {17}, reason: 'the next one’s stays shut');
    });

    testWidgets('a cover of AutoMod’s lifted', (tester) async {
      final c = await open(tester, [for (var i = 0; i < 20; i++) {...msg(i, text: 'rude $i'), 'flagged': true}]);
      Set<int> lifted() => {
            for (var i = 0; i < 20; i++)
              if (tester.any(inTile(i, find.text('rude $i', findRichText: true)))) i
          };
      expect(lifted(), isEmpty);
      await tester.tap(inTile(17, find.text('Flagged by AutoMod, tap to show')));
      await tester.pump();
      expect(lifted(), {17});
      c.show([...c.msgs, msg(1000)]);
      await tester.pump();
      expect(lifted(), {17}, reason: 'the next one’s stays covered');
    });

    testWidgets('a voice message half played: it plays on, and no other', (tester) async {
      final audio = _Audio(tester);
      final asked = audio.asked;
      final c = await open(tester, [for (var i = 0; i < 20; i++) voice(i)]);
      Finder play(int i) => inTile(i, find.byIcon(Icons.play_arrow_rounded, skipOffstage: false));
      Finder pause(int i) => inTile(i, find.byIcon(Icons.pause_rounded, skipOffstage: false));
      Set<int> shown() => {for (var i = 0; i < 20; i++) if (tester.any(pause(i))) i};
      await tester.tap(play(17));
      await tester.pump();
      await tester.pump(const Duration(seconds: 1));
      expect(shown(), {17});
      expect(asked, ['play /data/voice17.m4a']);

      c.show([...c.msgs, voice(1000)]);
      await tester.pump();
      expect(shown(), {17}, reason: 'the row that plays is its own');
      // Paused and played again: the same file.
      await tester.tap(pause(17));
      await tester.pump();
      await tester.tap(play(17));
      await tester.pump();
      expect(asked, ['play /data/voice17.m4a', 'pause', 'play /data/voice17.m4a']);

      // The chat moves on by far more than the list lays out: it plays on.
      for (var n = 0; n < 5; n++) {
        c.show([...c.msgs, for (var i = 0; i < 8; i++) msg(1001 + n * 8 + i)]);
        await tester.pump(const Duration(milliseconds: 250));
      }
      expect(tester.any(tile(17)), isFalse, reason: 'out of view by now');
      expect(asked.last, 'play /data/voice17.m4a', reason: 'not paused');
      expect(shown(), {17});
      // Stopped, its row goes like any other.
      audio.playing = false;
      await tester.pump(const Duration(milliseconds: 250));
      await tester.pump();
      await tester.pump();
      expect(built(17), findsNothing);
    });

    testWidgets('a voice message plays on out of view, and the chat stays where it is read', (tester) async {
      final audio = _Audio(tester);
      final c = await open(tester, [for (var i = 0; i < 80; i++) i == 78 ? voice(i) : msg(i, picture: shapeOf(i))]);
      await tester.tap(inTile(78, find.byIcon(Icons.play_arrow_rounded)));
      await tester.pump();
      await tester.pump(const Duration(seconds: 1));
      await scrollUp(tester, c, 3000);
      await tester.pump(const Duration(milliseconds: 500));
      final was = inView(tester);
      c.show([...c.msgs, msg(1000)]);
      await frames(tester, was, 'one');
      c.show([...c.msgs, for (var i = 1001; i < 1041; i++) msg(i)]);
      await frames(tester, was, 'a burst');
      expect(audio.asked, ['play /data/voice78.m4a'], reason: 'not paused');
      await tester.pumpWidget(const SizedBox());
      expect(audio.asked.last, 'pause', reason: 'the chat left, it stops');
    });

    testWidgets('a video’s first frame', (tester) async {
      final posters = {for (var i = 0; i < 20; i++) '/data/film$i.mp4': await png(tester, 60 + i, 40)};
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(NativePlayer.channel,
          (c) async => c.method == 'probe' ? {'png': posters[(c.arguments as Map)['path']], 'width': 480, 'height': 270, 'duration_ms': 4000} : null);
      addTearDown(() => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(NativePlayer.channel, null));
      final c = await open(tester, [
        for (var i = 0; i < 20; i++)
          {
            ...msg(i),
            'spans': const <Json>[],
            'attachments': [
              {'id': 'film$i', 'content_type': 'video/mp4', 'size': 5000, 'kind': 'video', 'width': 480, 'height': 270}
            ],
          }
      ], decoded: false);
      List<int> wrong() => [
            for (var i = 0; i < 20; i++)
              for (final e in inTile(i, find.byType(Image, skipOffstage: false)).evaluate())
                if (!listEquals(((e.widget as Image).image as MemoryImage).bytes, posters['/data/film$i.mp4'])) i
          ];
      await tester.pump(const Duration(milliseconds: 100));
      expect(tester.any(inTile(18, find.byType(Image))), isTrue);
      expect(wrong(), isEmpty);
      c.show([...c.msgs, msg(1000)]);
      for (var n = 0; n < 5; n++) {
        await tester.pump(const Duration(milliseconds: 16));
        expect(wrong(), isEmpty, reason: 'frame $n');
        expect(tester.any(inTile(18, find.byType(Image))), isTrue, reason: 'frame $n');
      }
    });
  });

  testWidgets('two messages with one author and time are two rows', (tester) async {
    final twin = {...msg(5, text: 'the other'), 'ephemeral': false};
    final c = await open(tester, [for (var i = 0; i < 6; i++) msg(i), twin]);
    expect(tile(5), findsNWidgets(2));
    c.show([...c.msgs, msg(1000)]);
    await tester.pump();
    expect(tile(5), findsNWidgets(2));
    expect(find.text('the other', findRichText: true), findsOneWidget);
    expect(find.text('message 5', findRichText: true), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('scrolled away and back, a picture is there in the first frame; one no longer decoded keeps its box', (tester) async {
    // Its sender didn't say its size, so only we know.
    final c = await open(tester, [for (var i = 0; i < 80; i++) msg(i, picture: shapeOf(i), unsaid: true)], up: 3000);
    final p = inView(tester).first;
    for (final decoded in [true, false]) {
      c.jumps.controller.jumpTo(0);
      await tester.pumpAndSettle();
      expect(built(p.i), findsNothing, reason: 'its row is gone');
      if (!decoded) {
        imageCache.clear();
        imageCache.clearLiveImages();
      }
      var there = false, frames = 0;
      unawaited(c.jumps.reveal(messageKey(p.msg), animate: false).then((ok) => there = ok));
      while (!there || !tester.any(tile(p.i))) {
        expect(frames++, lessThan(60));
        await tester.pump(const Duration(milliseconds: 16));
        // From the first frame it's built in, out of view or not.
        if (!tester.any(built(p.i))) continue;
        expect(waiting(p.i), findsNothing);
        if (decoded) expect(drawn(tester, p.i), isTrue, reason: 'drawn in the first frame');
        expect(tester.getSize(find.descendant(of: built(p.i), matching: find.byType(Image, skipOffstage: false))), p.at.size, reason: 'in its box');
      }
      await pumpUntil(tester, () => drawn(tester, p.i), 'the picture again');
      expect(tester.getSize(pictureOf(p.i)), p.at.size);
    }
  });

  testWidgets('a picture that can’t be had keeps its note while it’s asked for again', (tester) async {
    // The store forgets a failed load, so each draw asks again.
    Widget page() => MaterialApp(
          theme: buildTheme(),
          home: Scaffold(body: ListView(children: [MessageTile(store: store, msg: msg(3, picture: const Size(300, 150)), grouped: false)])),
        );
    store.give('pic3', null);
    await tester.pumpWidget(page());
    await tester.pumpAndSettle();
    expect(find.text('Couldn’t load the image'), findsOneWidget);
    final size = tester.getSize(find.byType(MessageTile));
    store._loads.clear();
    await tester.pumpWidget(page());
    expect(find.text('Couldn’t load the image'), findsOneWidget);
    expect(find.byType(CircularProgressIndicator), findsNothing);
    expect(tester.getSize(find.byType(MessageTile)), size);
    // And shows once it is.
    store.give('pic3', await png(tester, 300, 150));
    await pumpUntil(tester, () => drawn(tester, 3), 'the picture');
    expect(tester.getSize(pictureOf(3)), const Size(300, 150));
  });

  group('loaded before, drawn in the first frame:', () {
    late Directory dir;
    setUpAll(() => dir = Directory.systemTemp.createTempSync('sg-steady-'));
    tearDownAll(() => dir.deleteSync(recursive: true));

    Json file(String id, String kind) => {'id': id, 'content_type': kind == 'picture' ? 'image/png' : 'video/mp4', 'size': 5000, 'kind': kind};
    final someone = 'c' * 36;
    final things = <String, Widget Function()>{
      'a message’s picture': () => AttachmentView(store: store, a: file('it', 'picture'), msg: const {'author': 'ada', 'sent_at': 1}),
      'a link’s picture': () => LinkPreviewCard(store: store, p: {'url': 'https://example.org', 'display_title': 'Example', 'image': file('it', 'picture')}),
      'a person’s photo': () => PersonAvatar(store: store, name: 'Ada', seed: someone),
      'a webhook’s picture': () => WebhookAvatar(store: store, name: 'Dee', picture: file('it', 'picture')),
      'a media post’s cover': () => SizedBox(width: 100, height: 100, child: MediaCover(store: store, cover: file('it', 'picture'))),
      'an emoji': () => PackImage(store: store, packId: 'p', packKey: 'k', stickerId: 1, size: 20),
      'a video’s first frame': () => AttachmentView(store: store, a: file('film', 'video'), msg: const {'author': 'ada', 'sent_at': 2}),
      'Signal’s GIF': () => AttachmentView(store: store, a: file('film', 'gif'), msg: const {'author': 'ada', 'sent_at': 3}),
    };
    for (final MapEntry(key: what, value: thing) in things.entries) {
      testWidgets(what, (tester) async {
        final film = File('${dir.path}/film.mp4')..writeAsBytesSync(const [0]);
        store = _Store(film.path);
        final bytes = await png(tester, 240, 180);
        for (final id in ['it', someone, 'p:1']) {
          store.give(id, bytes);
        }
        tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
            NativePlayer.channel, (c) async => c.method == 'probe' ? {'png': bytes, 'width': 240, 'height': 180, 'duration_ms': 4000} : null);
        addTearDown(() => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(NativePlayer.channel, null));

        final it = GlobalKey();
        Future<void> page(bool there) => tester.pumpWidget(MaterialApp(
              theme: buildTheme(),
              home: Scaffold(body: Center(child: there ? KeyedSubtree(key: it, child: thing()) : const SizedBox())),
            ));
        // A photo is a CircleAvatar's: drawn as soon as it has it.
        bool shown() =>
            tester.widgetList<RawImage>(find.byType(RawImage)).any((r) => r.image != null) ||
            tester.widgetList<CircleAvatar>(find.byType(CircleAvatar)).any((c) => c.backgroundImage != null);
        await page(true);
        await pumpUntil(tester, shown, what);
        await tester.pump(const Duration(milliseconds: 300));
        final size = tester.getSize(find.byKey(it));
        await page(false);
        expect(shown(), isFalse);
        await page(true);
        expect(shown(), isTrue, reason: 'in the first frame');
        expect(find.byType(CircularProgressIndicator), findsNothing);
        expect(tester.getSize(find.byKey(it)), size, reason: 'and as big as it was');
        await page(false);
      });
    }
  });

  test('a picture’s size: its sender’s word, until it’s drawn otherwise', () {
    const max = Size(320, 320);
    expect(PictureSizes.of('a', null, max), isNull);
    expect(PictureSizes.of('a', const Size(1200, 900), max), const Size(320, 240));
    expect(PictureSizes.of('a', const Size(100, 50), max), const Size(100, 50), reason: 'never larger than it is');
    // Decoded smaller, its height is rounded: still the sender's.
    final said = PictureSizes.of('b', const Size(1000, 751), max)!;
    expect(PictureSizes.drew('b', const Size(960, 721), const Size(1000, 751), max), said);
    // The sender was wrong (it lies on its side, say): as it's drawn.
    expect(PictureSizes.drew('c', const Size(480, 640), const Size(640, 480), max), const Size(240, 320));
    expect(PictureSizes.of('c', const Size(640, 480), max), const Size(240, 320));
    // Not to be had: nothing, until it is.
    PictureSizes.none('d');
    expect(PictureSizes.of('d', const Size(640, 480), max), Size.zero);
    expect(PictureSizes.drew('d', const Size(640, 480), const Size(640, 480), max), const Size(320, 240));
    expect(PictureSizes.of('d', null, max), const Size(320, 240));
  });
}
