// The image viewer (image_viewer.dart): it opens on the picture tapped,
// double-tap and pinch zoom it, sideways swipes and arrow keys page through
// the chat's pictures, ✕, Esc and a swipe down close it, and a full size
// that can't be had leaves the chat's copy with a note and Retry. Also the
// chat's gallery, the zoom arithmetic, and the custom emoji card
// (emoji_info.dart). The native side (Save into Photos, the share sheet)
// isn't loaded under `flutter test`.
import 'dart:convert';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/gestures.dart' show kDoubleTapTimeout;
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/emoji_info.dart';
import 'package:signal_guilds/image_viewer.dart';
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';

/// A 1×1 PNG.
final png = base64Decode('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==');

ViewerItem pic(String name, {Future<Uint8List?> Function()? load, Uint8List? thumb, Json? message}) => ViewerItem(
    name: name, load: load ?? () async => png, thumb: thumb, size: 2048, width: 800, height: 600, mime: 'image/png', message: message);

/// A page with a button that opens the viewer, as the chat does.
Widget host(List<ViewerItem> items, {int index = 0, List<String>? log}) => MaterialApp(
      debugShowCheckedModeBanner: false,
      theme: buildTheme(),
      home: Builder(
        builder: (context) => Scaffold(
          body: Center(
            child: TextButton(
              onPressed: () => Navigator.of(context).push(PageRouteBuilder<void>(
                opaque: false,
                pageBuilder: (_, __, ___) => MediaViewer(
                  items: items,
                  initial: index,
                  onSave: (it, b) async {
                    log?.add('save ${it.name} ${b.length}');
                    return 'Saved to Photos';
                  },
                  onShare: (it, b) async {
                    log?.add('share ${it.name}');
                    return null;
                  },
                  onGoTo: (m) => log?.add('goto ${m['sent_at']}'),
                ),
              )),
              child: const Text('open'),
            ),
          ),
        ),
      ),
    );

Future<MediaViewerState> open(WidgetTester tester, List<ViewerItem> items, {int index = 0, List<String>? log}) async {
  await tester.pumpWidget(host(items, index: index, log: log));
  await tester.tap(find.text('open'));
  await tester.pumpAndSettle();
  return tester.state<MediaViewerState>(find.byType(MediaViewer));
}

double zoomOf(WidgetTester tester) => tester.widget<Transform>(find.byKey(const ValueKey('viewer-zoom'))).transform.getMaxScaleOnAxis();

Future<void> doubleTap(WidgetTester tester, Offset at) async {
  await tester.tapAt(at);
  await tester.pump(const Duration(milliseconds: 60));
  await tester.tapAt(at);
  await tester.pumpAndSettle();
}

final gestures = find.byKey(const ValueKey('viewer-gestures'));

void main() {
  test('zooming keeps the point under the finger, and panning stays on the picture', () {
    // 2× about a point 200 right of centre: the picture moves 200 left.
    expect(zoomAbout(Offset.zero, 1, 2, const Offset(200, 0)), const Offset(-200, 0));
    // And back: where it was.
    expect(zoomAbout(const Offset(-200, 0), 2, 1, const Offset(200, 0)), Offset.zero);
    // An 800×400 picture at 2× on an 800×600 screen: 400 each way across,
    // 100 up and down.
    expect(clampPan(const Offset(-900, 300), const Size(800, 400), 2, const Size(800, 600)), const Offset(-400, 100));
    // Fitted, it can't move.
    expect(clampPan(const Offset(50, -50), const Size(800, 400), 1, const Size(800, 600)), Offset.zero);
    expect(sniffImageMime(png), 'image/png');
    expect(sniffImageMime([0xFF, 0xD8, 0xFF, 0xE0]), 'image/jpeg');
    expect(sniffImageMime(utf8.encode('GIF89a')), 'image/gif');
  });

  testWidgets('opens on the picture tapped, with its name, size and pixels', (tester) async {
    final v = await open(tester, [pic('a.png'), pic('b.png'), pic('c.png')], index: 1);
    expect(v.index, 1);
    expect(find.text('b.png'), findsOneWidget);
    final details = tester.widget<Text>(find.byKey(const ValueKey('viewer-details'))).data!;
    expect(details, contains('800×600'));
    expect(details, contains('2 of 3'));
    expect(details, contains('KB'));
    expect(zoomOf(tester), 1);
  });

  testWidgets('double-tap zooms to 2× at the finger, and back', (tester) async {
    final v = await open(tester, [pic('a.png')]);
    // The test screen is 800×600: 200 right of centre.
    await doubleTap(tester, const Offset(600, 300));
    expect(v.scale, 2);
    expect(zoomOf(tester), 2);
    expect(v.offset, const Offset(-200, 0));
    // A drag now pans rather than pages or closes.
    await tester.drag(gestures, const Offset(150, 80));
    await tester.pumpAndSettle();
    expect(v.scale, 2);
    expect(v.offset.dx, greaterThan(-200));
    expect(find.byType(MediaViewer), findsOneWidget);
    await doubleTap(tester, const Offset(400, 300));
    expect(v.scale, 1);
    expect(v.offset, Offset.zero);
  });

  testWidgets('pinch zooms', (tester) async {
    final v = await open(tester, [pic('a.png')]);
    const c = Offset(400, 300);
    final a = await tester.startGesture(c - const Offset(40, 0), pointer: 1);
    final b = await tester.startGesture(c + const Offset(40, 0), pointer: 2);
    for (var i = 0; i < 6; i++) {
      await a.moveBy(const Offset(-20, 0));
      await b.moveBy(const Offset(20, 0));
      await tester.pump();
    }
    await a.up();
    await b.up();
    await tester.pumpAndSettle();
    expect(v.scale, greaterThan(1.5));
    expect(find.byType(MediaViewer), findsOneWidget);
  });

  testWidgets('swipes and arrow keys page through the pictures', (tester) async {
    final v = await open(tester, [pic('a.png'), pic('b.png'), pic('c.png')]);
    await tester.drag(gestures, const Offset(-300, 0));
    await tester.pumpAndSettle();
    expect(v.index, 1);
    expect(find.text('b.png'), findsOneWidget);
    await tester.drag(gestures, const Offset(300, 0));
    await tester.pumpAndSettle();
    expect(v.index, 0);
    // Past the first there's nowhere to go.
    await tester.drag(gestures, const Offset(300, 0));
    await tester.pumpAndSettle();
    expect(v.index, 0);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
    await tester.pumpAndSettle();
    expect(v.index, 2);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowLeft);
    await tester.pumpAndSettle();
    expect(v.index, 1);
  });

  testWidgets('✕, Esc and a swipe down close it', (tester) async {
    await open(tester, [pic('a.png')]);
    await tester.tap(find.byKey(const ValueKey('viewer-close')));
    await tester.pumpAndSettle();
    expect(find.byType(MediaViewer), findsNothing);

    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.byType(MediaViewer), findsNothing);

    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    // A short one springs back.
    await tester.timedDrag(gestures, const Offset(0, 60), const Duration(milliseconds: 600));
    await tester.pumpAndSettle();
    expect(find.byType(MediaViewer), findsOneWidget);
    await tester.drag(gestures, const Offset(0, 260));
    await tester.pumpAndSettle();
    expect(find.byType(MediaViewer), findsNothing);
  });

  testWidgets('that a picture couldn’t be loaded fits a small phone at the largest text', (tester) async {
    tester.view
      ..physicalSize = const Size(960, 1704)
      ..devicePixelRatio = 3;
    tester.platformDispatcher.textScaleFactorTestValue = 3.2;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    for (final thumb in [null, png]) {
      await open(tester, [pic('a.png', thumb: thumb, load: () async => null)]);
      final note = tester.getRect(find.byKey(const ValueKey('viewer-fallback')));
      expect(note.left >= 0 && note.right <= 320, isTrue, reason: '$note');
      for (final words in [find.textContaining('Couldn\'t load'), find.text('Retry')]) {
        final r = tester.getRect(words);
        expect(note.expandToInclude(r), note, reason: '$r in $note');
      }
      await tester.pumpWidget(const SizedBox());
    }
  });

  testWidgets('a full size that can’t be had leaves the chat’s copy, with Retry', (tester) async {
    var tries = 0;
    await open(tester, [
      pic('a.png', thumb: png, load: () async {
        tries++;
        return null;
      }),
      pic('b.png', load: () async => null),
    ]);
    // (The next page is built beside it, off screen.)
    expect(find.descendant(of: find.byKey(const ValueKey('viewer-zoom')), matching: find.byKey(const ValueKey('viewer-fallback'))), findsOneWidget);
    expect(find.textContaining('full-size'), findsOneWidget);
    // Nothing to save until it's in.
    expect(tester.widget<TextButton>(find.byKey(const ValueKey('viewer-save'))).onPressed, isNull);
    // Taps on the page wait out a double-tap.
    await tester.tap(find.text('Retry').first);
    await tester.pump(kDoubleTapTimeout * 2);
    await tester.pumpAndSettle();
    expect(tries, 2);
    // No copy at all: says so.
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
    await tester.pumpAndSettle();
    expect(find.textContaining('load this picture'), findsOneWidget);
  });

  testWidgets('Save and Go to message act on the picture shown', (tester) async {
    final log = <String>[];
    await open(tester, [pic('a.png', message: {'sent_at': 42})], log: log);
    await tester.tap(find.byKey(const ValueKey('viewer-save')));
    await tester.pump();
    // What Save said shows over the picture (the chat's notices are under it), then goes.
    expect(find.descendant(of: find.byKey(const ValueKey('viewer-note')), matching: find.text('Saved to Photos')), findsOneWidget);
    await tester.pump(const Duration(seconds: 2));
    expect(find.byKey(const ValueKey('viewer-note')), findsNothing);
    await tester.tap(find.byKey(const ValueKey('viewer-goto')));
    await tester.pumpAndSettle();
    expect(log, ['save a.png ${png.length}', 'goto 42']);
    // A tap on the picture hides the bars, and another brings them back.
    await tester.tapAt(const Offset(400, 300));
    await tester.pump(kDoubleTapTimeout * 2);
    expect(find.byKey(const ValueKey('viewer-save')), findsNothing);
    await tester.tapAt(const Offset(400, 300));
    await tester.pump(kDoubleTapTimeout * 2);
    expect(find.byKey(const ValueKey('viewer-save')), findsOneWidget);
  });

  testWidgets('Go to message stays in the server shown (no server would mean Home)', (tester) async {
    Json att(String id) => {'id': id, 'content_type': 'image/png', 'size': 100, 'kind': 'picture'};
    final msg = {'group': 'general', 'author': 'ada', 'sent_at': 7, 'attachments': [att('one')]};
    for (final (shown, want) in [('s1', 's1'), ('home', null)]) {
      final store = _Store([msg])..serverId = shown;
      await tester.pumpWidget(const SizedBox()); // the last viewer goes with its app
      await tester.pumpWidget(MaterialApp(
        theme: buildTheme(),
        home: Builder(builder: (ctx) => Scaffold(body: Center(child: TextButton(onPressed: () => viewAttachment(ctx, store, att('one'), msg: msg), child: const Text('open'))))),
      ));
      await tester.tap(find.text('open'));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('viewer-goto')));
      await tester.pumpAndSettle();
      expect(store.jumps, [('general', 'ada', 7, want)], reason: 'from $shown');
    }
  });

  test('the gallery is the chat’s pictures, oldest first, from the one tapped', () {
    // Each with the kind core gives it.
    Json att(String id, [String type = 'image/png', String kind = 'picture']) => {'id': id, 'content_type': type, 'size': 100, 'kind': kind};
    final store = _Store([
      {'author': 'ada', 'sent_at': 1, 'attachments': [att('one')]},
      {'author': 'ada', 'sent_at': 2, 'attachments': [att('log', 'text/plain', 'file'), att('two'), att('three', 'image/jpeg')]},
      {'author': 'bob', 'sent_at': 3, 'view_once': true, 'attachments': [att('secret')]},
      {'author': 'bob', 'sent_at': 4, 'attachments': [att('four', 'image/gif')]},
    ]);
    final g = chatGallery(store, att('three'), msg: store.messages[1]);
    expect(g.items.map((i) => i.name), ['photo.png', 'photo.png', 'photo.jpg', 'photo.gif']);
    expect(g.index, 2);
    expect(g.items[2].message?['sent_at'], 2);
    // In a thread (not the chat shown): that message's own, no Go to.
    final t = chatGallery(store, att('x'), msg: {'author': 'cy', 'sent_at': 9, 'attachments': [att('w'), att('x')]});
    expect(t.items.length, 2);
    expect(t.index, 1);
    expect(t.items[1].message, isNull);
  });

  testWidgets('a custom emoji’s card: big, its name and its server', (tester) async {
    final store = _Store([]);
    final seg = {'t': 'custom', 'name': 'owl', 'pack_id': 'p', 'pack_key': 'k', 'sticker_id': 3, 'fallback': '🦉'};
    store.emoji = [seg];
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: Builder(builder: (context) => Scaffold(body: TextButton(onPressed: () => showEmojiInfo(context, store, seg), child: const Text('go')))),
    ));
    await tester.tap(find.text('go'));
    await tester.pumpAndSettle();
    expect(find.text(':owl:'), findsOneWidget);
    expect(find.text('A custom emoji from Night Owls'), findsOneWidget);
    expect(find.text('Animated'), findsOneWidget);
  });
}

/// Just what the gallery and the emoji card read.
class _Store extends Fake implements GuildStore {
  _Store(this.messages);
  @override
  List<Json> messages;
  @override
  List<Json> emoji = [];
  @override
  List<Json> servers = [
    {'id': 's1', 'name': 'Night Owls'}
  ];
  @override
  String? serverId = 's1';
  @override
  bool get isHome => serverId == 'home';
  final jumps = <(String, String, int, String?)>[];
  @override
  Future<void> jumpToMessage(String group, String author, int sentAt, {String? server}) async => jumps.add((group, author, sentAt, server));
  @override
  Set<String> animatedEmoji = {'owl'};
  @override
  List<Json> attachmentsOf(Json msg) => ((msg['attachments'] as List?) ?? const []).cast<Json>();
  @override
  Future<Uint8List?> attachmentBytes(Json a) async => png;
  @override
  Future<Uint8List?> image(String packId, String packKey, int stickerId) async => null;
  @override
  List<Json>? segmentsOf(String text) => [
        {'t': 'text', 'text': text}
      ];
}
