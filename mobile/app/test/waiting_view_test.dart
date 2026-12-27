// A photo or video waiting to be sent opens full size from its thumbnail
// (waiting_view.dart; DESIGN.md, Image viewer: Before it's sent): in the
// channel's composer, a thread's, New Post and a share from another app.
// The viewer has the ones waiting with it a swipe away, Remove and nothing
// that needs a sent message; closing leaves the chat as it was. The session
// is a fake; core's words come from the host library.
import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/attachments.dart';
import 'package:signal_guilds/forum.dart' show showNewMediaPost;
import 'package:signal_guilds/image_viewer.dart';
import 'package:signal_guilds/messages.dart' show ChannelView;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/player.dart' show NativePlayer, VideoStage;
import 'package:signal_guilds/share_in.dart';
import 'package:signal_guilds/staging.dart' show WaitingFiles;
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';
import 'package:signal_guilds/threads.dart' show ThreadScreen;
import 'package:signal_guilds/waiting_view.dart';

import 'pump_until.dart';

final _png = base64Decode('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==');

/// A 40×20 JPEG, with no EXIF.
final _jpeg = base64Decode(
    '/9j/wAARCAAUACgDASIAAhEBAxEB/8QAHwAAAQUBAQEBAQEAAAAAAAAAAAECAwQFBgcICQoL/8QAtRAAAgEDAwIEAwUFBAQAAAF9AQIDAAQRBRIhMUEGE1Fh'
    'ByJxFDKBkaEII0KxwRVS0fAkM2JyggkKFhcYGRolJicoKSo0NTY3ODk6Q0RFRkdISUpTVFVWV1hZWmNkZWZnaGlqc3R1dnd4eXqDhIWGh4iJipKTlJWWl5iZ'
    'mqKjpKWmp6ipqrKztLW2t7i5usLDxMXGx8jJytLT1NXW19jZ2uHi4+Tl5ufo6erx8vP09fb3+Pn6/8QAHwEAAwEBAQEBAQEBAQAAAAAAAAECAwQFBgcICQoL'
    '/8QAtREAAgECBAQDBAcFBAQAAQJ3AAECAxEEBSExBhJBUQdhcRMiMoEIFEKRobHBCSMzUvAVYnLRChYkNOEl8RcYGRomJygpKjU2Nzg5OkNERUZHSElKU1RV'
    'VldYWVpjZGVmZ2hpanN0dXZ3eHl6goOEhYaHiImKkpOUlZaXmJmaoqOkpaanqKmqsrO0tba3uLm6wsPExcbHyMnK0tPU1dbX2Nna4uPk5ebn6Onq8vP09fb3'
    '+Pn6/9sAQwAPDw8PDw8aDw8aJBoaGiQxJCQkJDE+MTExMTE+Sz4+Pj4+PktLS0tLS0tLWlpaWlpaaWlpaWl2dnZ2dnZ2dnZ2/9sAQwESExMeHB40HBw0e1RF'
    'VHt7e3t7e3t7e3t7e3t7e3t7e3t7e3t7e3t7e3t7e3t7e3t7e3t7e3t7e3t7e3t7e3t7/90ABAAD/9oADAMBAAIRAxEAPwDqKKKK8w8gKKKKACiiigD/0Ooo'
    'oorzDyAooooAKKKKAP/Z');

/// [_jpeg] as a phone held upright writes one: its pixels lying on their
/// side, and EXIF saying to turn them (orientation 6), so it's 20×40.
Uint8List _turned() => Uint8List.fromList([
      ..._jpeg.take(2),
      0xFF, 0xE1, 0, 34, //
      ...'Exif'.codeUnits, 0, 0, ...'MM'.codeUnits, 0, 42, 0, 0, 0, 8, //
      0, 1, 0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, 6, 0, 0, 0, 0, 0, 0, //
      ..._jpeg.skip(2),
    ]);

class _Guild extends Fake implements Guild {
  final calls = <(String, Json)>[];
  @override
  Stream<Json> get changes => const Stream.empty();
  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    calls.add((method, params));
    return switch (method) {
      'messages' || 'follow_targets' || 'threads' || 'thread_messages' || 'share_targets' => <dynamic>[],
      _ => null,
    };
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  const channel = MethodChannel('signal_guilds/files');
  late Directory dir;
  late PickedFile picked;

  PickedFile file(String name, {List<int>? bytes, String mime = 'image/png'}) {
    final b = bytes ?? _png;
    final f = File('${dir.path}/$name')..writeAsBytesSync(b);
    return PickedFile(path: f.path, name: name, size: b.length, mime: mime);
  }

  setUpAll(() => dir = Directory.systemTemp.createTempSync('sg-waiting-view-'));
  tearDownAll(() => dir.deleteSync(recursive: true));
  setUp(() {
    messenger.setMockMethodCallHandler(channel, (call) async => switch (call.method) {
          'tempDir' => dir.path,
          'pick' => {'path': picked.path, 'name': picked.name, 'size': picked.size, 'mime': picked.mime},
          _ => null,
        });
    messenger.setMockMethodCallHandler(NativePlayer.channel, (_) async => null);
  });
  tearDown(() {
    messenger.setMockMethodCallHandler(channel, null);
    messenger.setMockMethodCallHandler(NativePlayer.channel, null);
  });

  /// #general, with [files] waiting and [text] in its box.
  Future<GuildStore> general(WidgetTester tester, List<PickedFile> files, {String text = ''}) async {
    tester.view.physicalSize = const Size(1080, 2400);
    tester.view.devicePixelRatio = 2;
    addTearDown(tester.view.reset);
    final store = GuildStore(_Guild());
    await tester.runAsync(() => store.selectChannel({'group': 'g1', 'name': 'general', 'kind': 'text', 'can_send': true, 'joined': true}));
    store.shareDraft = ShareDraft(group: 'g1', text: text, files: files);
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: Scaffold(body: ListenableBuilder(listenable: store, builder: (_, __) => ChannelView(store: store))),
    ));
    await tester.pump();
    return store;
  }

  final viewer = find.byType(MediaViewer);
  final details = find.byKey(const ValueKey('viewer-details'));
  Finder thumb(String name) => find.byKey(ValueKey('open-waiting-$name'));

  /// Until the viewer has the picture shown and its fade is over.
  Future<void> open(WidgetTester tester, String name) async {
    await tester.tap(thumb(name));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    await pumpUntil(tester, () => (tester.widget<Text>(details).data ?? '').contains('×'), 'the picture’s size in the viewer');
  }

  Future<void> settle(WidgetTester tester) async {
    for (var i = 0; i < 6; i++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
  }

  List<String> waiting(WidgetTester tester) =>
      [for (final f in tester.widgetList<WaitingFiles>(find.byType(WaitingFiles)).expand((w) => w.files)) f.name];

  testWidgets('several: it opens on the one tapped, the others beside it, with Remove and nothing else', (tester) async {
    await general(tester, [file('owl.png'), file('moon.png'), file('notes.txt', mime: 'text/plain'), file('fox.png')]);
    expect(thumb('notes.txt'), findsNothing, reason: 'not a picture: as it was');
    await open(tester, 'moon.png');
    expect(find.descendant(of: viewer, matching: find.text('moon.png')), findsOneWidget);
    expect(tester.widget<Text>(details).data, contains('2 of 3'));
    for (final k in ['viewer-save', 'viewer-share', 'viewer-goto', 'viewer-link']) {
      expect(find.byKey(ValueKey(k)), findsNothing, reason: '$k: it hasn’t been sent');
    }
    expect(find.descendant(of: viewer, matching: find.text('Remove Attachment')), findsOneWidget);

    // Remove takes the one shown; the next one is there.
    await tester.tap(find.byKey(const ValueKey('viewer-remove')));
    await settle(tester);
    expect(find.descendant(of: viewer, matching: find.text('fox.png')), findsOneWidget);
    expect(waiting(tester), ['owl.png', 'notes.txt', 'fox.png']);
    // The last one's: the one before.
    await tester.tap(find.byKey(const ValueKey('viewer-remove')));
    await settle(tester);
    expect(find.descendant(of: viewer, matching: find.text('owl.png')), findsOneWidget);
    expect(waiting(tester), ['owl.png', 'notes.txt']);
    // None left to show: it closes, and the file it can't show still waits.
    await tester.tap(find.byKey(const ValueKey('viewer-remove')));
    await settle(tester);
    expect(viewer, findsNothing);
    expect(waiting(tester), ['notes.txt']);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('zoom, the arrow keys and Esc work; the small ✕ removes and never opens', (tester) async {
    await general(tester, [file('owl.png'), file('moon.png')]);
    await open(tester, 'owl.png');
    final at = tester.getCenter(find.byKey(const ValueKey('viewer-gestures')));
    await tester.tapAt(at);
    await tester.pump(const Duration(milliseconds: 60));
    await tester.tapAt(at);
    await settle(tester);
    expect(tester.widget<Transform>(find.byKey(const ValueKey('viewer-zoom'))).transform.getMaxScaleOnAxis(), 2);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
    await settle(tester);
    expect(find.descendant(of: viewer, matching: find.text('moon.png')), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await settle(tester);
    expect(viewer, findsNothing);
    expect(waiting(tester), ['owl.png', 'moon.png']);

    await tester.tap(find.descendant(of: find.byKey(const ValueKey('waiting-file-0')), matching: find.byIcon(Icons.close)));
    await settle(tester);
    expect(viewer, findsNothing);
    expect(waiting(tester), ['moon.png']);
    // One alone: its line, its view-once switch and its ✕.
    await tester.enterText(find.byType(TextField), 'from the roof');
    await tester.tap(find.byTooltip('View once: off'));
    await settle(tester);
    expect(viewer, findsNothing);
    expect(find.byTooltip('View once: on'), findsOneWidget);
    await open(tester, 'moon.png');
    await tester.tap(find.byKey(const ValueKey('viewer-close')));
    await settle(tester);
    expect(find.byTooltip('View once: on'), findsOneWidget, reason: 'as it was');
    await tester.tap(find.byTooltip('Remove Attachment'));
    await settle(tester);
    expect(viewer, findsNothing);
    expect(find.byType(WaitingFiles), findsNothing);
    expect(find.text('from the roof'), findsOneWidget, reason: 'what was typed, which view-once had put aside');
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('closing leaves the text, the caret and the keyboard as they were', (tester) async {
    await general(tester, [file('owl.png')], text: 'from the roof');
    final box = find.byType(TextField);
    TextEditingController text() => tester.widget<TextField>(box).controller!;
    bool focused() => tester.widget<TextField>(box).focusNode!.hasFocus;
    await tester.tap(box);
    await tester.pump();
    // The keyboard up.
    tester.view.viewInsets = const FakeViewPadding(bottom: 600);
    text().selection = const TextSelection.collapsed(offset: 4);
    await tester.pump();
    expect(tester.testTextInput.isVisible, isTrue);
    await open(tester, 'owl.png');
    expect(focused(), isFalse);
    await tester.tap(find.byKey(const ValueKey('viewer-close')));
    await settle(tester);
    expect(viewer, findsNothing);
    expect(text().value.text, 'from the roof');
    expect(text().selection, const TextSelection.collapsed(offset: 4));
    expect(focused(), isTrue);
    expect(tester.testTextInput.isVisible, isTrue);
    expect(waiting(tester), ['owl.png']);

    // Put away (Back, or a swipe on it), the box still focused: it stays so.
    tester.view.viewInsets = FakeViewPadding.zero;
    tester.testTextInput.hide();
    await tester.pump();
    await open(tester, 'owl.png');
    await tester.tap(find.byKey(const ValueKey('viewer-close')));
    await settle(tester);
    expect(focused(), isTrue);
    expect(tester.testTextInput.isVisible, isFalse);
    expect(text().selection, const TextSelection.collapsed(offset: 4));
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('a photo its EXIF turns shows upright, and its size reads so', (tester) async {
    await general(tester, [file('upright.jpg', bytes: _turned(), mime: 'image/jpeg'), file('flat.jpg', bytes: _jpeg, mime: 'image/jpeg')]);
    await open(tester, 'upright.jpg');
    expect(tester.widget<Text>(details).data, contains('20×40'));
    RawImage shown() => tester.widget<RawImage>(find.descendant(of: find.byKey(const ValueKey('viewer-picture-0')), matching: find.byType(RawImage)).first);
    await pumpUntil(tester, () => shown().image?.width == 20, 'the turned picture');
    expect(shown().image!.height, 40);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('a huge photo is decoded smaller, in its own shape', (tester) async {
    late Uint8List wide;
    await tester.runAsync(() async {
      final rec = ui.PictureRecorder();
      ui.Canvas(rec).drawRect(const Rect.fromLTWH(0, 0, 8192, 16), Paint()..color = Colors.teal);
      final img = await rec.endRecording().toImage(8192, 16);
      wide = (await img.toByteData(format: ui.ImageByteFormat.png))!.buffer.asUint8List();
      img.dispose();
    });
    await general(tester, [file('wide.png', bytes: wide)]);
    await open(tester, 'wide.png');
    expect(tester.widget<Text>(details).data, contains('8192×16'), reason: 'its own size is what it says');
    // The chat's thumbnail (192 wide) is there until it's in.
    final raw = find.descendant(of: find.byKey(const ValueKey('viewer-picture-0')), matching: find.byType(RawImage));
    await pumpUntil(tester, () => (tester.widget<RawImage>(raw.first).image?.width ?? 0) > 192, 'the full-size picture');
    final image = tester.widget<RawImage>(raw.first).image!;
    expect((image.width, image.height), (4096, 8));
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('a waiting video opens in the viewer’s player', (tester) async {
    await general(tester, [file('flight.mp4', mime: 'video/mp4')]);
    await tester.tap(thumb('flight.mp4'));
    await settle(tester);
    final it = tester.widget<MediaViewer>(viewer).items.single;
    expect(it.video, isTrue);
    expect(find.byType(VideoStage), findsOneWidget);
    expect(await tester.runAsync(() => it.videoFile!()), '${dir.path}/flight.mp4');
    expect(find.byKey(const ValueKey('viewer-share')), findsNothing);
    await tester.tap(find.byKey(const ValueKey('viewer-close')));
    await settle(tester);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('a screen reader hears what a tap does, on the picture and on its ✕', (tester) async {
    final handle = tester.ensureSemantics();
    await general(tester, [file('owl.png'), file('moon.png')]);
    expect(tester.getSemantics(thumb('owl.png')), isSemantics(label: 'Open owl.png', isButton: true, isImage: true, hasTapAction: true));
    expect(find.bySemanticsLabel('Remove owl.png'), findsOneWidget);
    handle.dispose();
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('a thread’s waiting files open too', (tester) async {
    tester.view.physicalSize = const Size(1080, 3200);
    tester.view.devicePixelRatio = 2;
    addTearDown(tester.view.reset);
    final store = GuildStore(_Guild());
    store
      ..serverId = 's'
      ..tree = {
        'categories': [
          {
            'channels': [
              {'group': 'g', 'name': 'general', 'kind': 'text', 'can_send': true, 'joined': true}
            ]
          }
        ]
      };
    messenger.setMockMethodCallHandler(channel, (call) async {
      if (call.method != 'pick') return null;
      return {
        'files': [
          for (final f in [file('owl.png'), file('moon.png')]) {'path': f.path, 'name': f.name, 'size': f.size, 'mime': f.mime}
        ],
        'failed': 0,
      };
    });
    final thread = {'id': 't1', 'name': 'Owls', 'group': 'g', 'root_author': 'ada', 'root_sent_at': 1, 'archived': false, 'can_manage': false};
    await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: ThreadScreen(store: store, thread: thread)));
    await tester.pump();
    await tester.tap(find.byTooltip('Upload a File or Send a Contact'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Photo'));
    await tester.pump();
    await open(tester, 'owl.png');
    await tester.tap(find.byKey(const ValueKey('viewer-remove')));
    await settle(tester);
    await tester.tap(find.byKey(const ValueKey('viewer-close')));
    await settle(tester);
    expect(waiting(tester), ['moon.png']);
    expect(find.byType(ThreadScreen), findsOneWidget, reason: 'the viewer closed, not the thread');
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('a share can be looked at before choosing the chat', (tester) async {
    final store = GuildStore(_Guild());
    late BuildContext context;
    await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: Builder(builder: (c) {
      context = c;
      return const Scaffold();
    })));
    unawaited(showSharePicker(context, store, SharedIn(text: '', files: [file('shared.png'), file('b.pdf', mime: 'application/pdf')])));
    await settle(tester);
    expect(find.byKey(const ValueKey('share-files')), findsOneWidget);
    await open(tester, 'shared.png');
    expect(find.byKey(const ValueKey('viewer-remove')), findsNothing);
    await tester.tap(find.byKey(const ValueKey('viewer-close')));
    await settle(tester);
    expect(find.text('Share to…'), findsOneWidget);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('New Post’s picture opens; Change chooses another; Remove takes it off the form', (tester) async {
    tester.view.physicalSize = const Size(1080, 2400);
    tester.view.devicePixelRatio = 2;
    addTearDown(tester.view.reset);
    final store = GuildStore(_Guild())..channel = {'group': 'g', 'name': 'sky', 'kind': 'media', 'tags': <String>[]};
    late BuildContext context;
    await tester.pumpWidget(MaterialApp(theme: buildTheme(), home: Builder(builder: (c) {
      context = c;
      return const Scaffold();
    })));
    unawaited(showNewMediaPost(context, store));
    await settle(tester);
    final tile = find.byKey(const ValueKey('post-file'));
    final change = find.byKey(const ValueKey('post-file-change'));
    picked = file('orion.png');
    await tester.tap(tile);
    await pumpUntil(tester, () => change.evaluate().isNotEmpty, 'the picked picture');
    await tester.tapAt(tester.getTopLeft(tile) + const Offset(40, 40));
    await settle(tester);
    expect(viewer, findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('viewer-close')));
    await settle(tester);
    picked = file('saturn.png');
    await tester.tap(change);
    await pumpUntil(tester, () => find.text('saturn.png').evaluate().isNotEmpty, 'the other picture');
    expect(viewer, findsNothing);
    await tester.tapAt(tester.getTopLeft(tile) + const Offset(40, 40));
    await settle(tester);
    await tester.tap(find.byKey(const ValueKey('viewer-remove')));
    await settle(tester);
    expect(viewer, findsNothing);
    expect(change, findsNothing);
    expect(find.text('saturn.png'), findsNothing);
    expect(tile, findsOneWidget, reason: 'the form is still open');
    await tester.pumpWidget(const SizedBox());
  });

  test('what the viewer shows of what waits', () {
    PickedFile f(String mime) => PickedFile(path: '/x', name: 'x', size: 1, mime: mime);
    expect([for (final m in ['image/jpeg', 'image/gif', 'video/quicktime', 'VIDEO/MP4']) viewableWaiting(f(m))], everyElement(isTrue));
    expect([for (final m in ['image/heic', 'image/svg+xml', 'application/pdf', 'audio/mpeg', '']) viewableWaiting(f(m))], everyElement(isFalse));
  });
}
