// A chat's photos, files and links on the phone (docs/design/chat-
// media.md): the tabs, the pictures by month, more as it's scrolled, the
// viewer going through the same list, what's deleted leaving both while
// they're open, and what a long press has. The words and the months are
// core's, through the host library; what's in the lists is a fake.

import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter/services.dart' show FontLoader;
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/chat_media.dart';
import 'package:signal_guilds/image_viewer.dart';
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/store.dart';
import 'package:signal_guilds/theme.dart';

const _day = 24 * 3600 * 1000;

/// Months apart, however long ago this runs.
final _now = DateTime.now().millisecondsSinceEpoch;

/// A 1×1 PNG.
final _png = base64Decode('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==');

Json _item(int at, {Json? attachment, Json? link, bool forward = true}) => {
      'group': 'g',
      'author': 'ada',
      'author_name': 'Ada',
      'is_me': false,
      'sent_at': at,
      'place': 0,
      'can_forward': forward,
      if (attachment != null) 'attachment': attachment,
      if (link != null) 'link': link,
    };

Json _picture(int n) => _item(_now - n * _day, attachment: {'id': 'p$n', 'content_type': 'image/png', 'kind': 'picture', 'file_name': 'owl $n.png', 'size': 1000, 'width': 1, 'height': 1});

class _Guild extends Fake implements Guild {
  final out = StreamController<Map<String, dynamic>>.broadcast(sync: true);
  final asked = <(String, Map<String, dynamic>)>[];

  /// Reading a page fails.
  bool down = false;

  /// Each tab's whole list, newest first.
  final lists = <String, List<Json>>{
    'media': [for (var n = 1; n <= 100; n++) _picture(n)],
    'files': [_item(_now, attachment: {'id': 'f', 'content_type': 'application/pdf', 'kind': 'file', 'file_name': 'notes.pdf', 'size': 12000})],
    'links': [_item(_now, link: {'url': 'https://example.org/owls', 'title': 'Owls', 'host': 'example.org'}, forward: false)],
    'audio': [],
  };

  @override
  Stream<Map<String, dynamic>> get changes => out.stream;

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    asked.add((method, params));
    if (method == 'share_targets') return <Json>[];
    if (method != 'chat_media' && method != 'chat_media_again') return null;
    if (down) throw Exception('no store');
    final all = lists[params['tab']]!;
    int past(Object? cursor) => cursor == null ? 0 : all.indexWhere((i) => (i['sent_at'] as int) < ((cursor as Map)['sent_at'] as int));
    final from = method == 'chat_media' ? past(params['before']) : 0;
    var to = method == 'chat_media' ? from + 40 : (params['to'] == null ? all.length : past(params['to']));
    if (from < 0 || to < 0 || to > all.length) to = all.length;
    final page = from < 0 ? <Json>[] : all.sublist(from, to);
    // As it comes from the worker: other maps each time.
    return jsonDecode(jsonEncode({
      'items': page,
      'next': to >= all.length ? null : {'sent_at': page.last['sent_at'], 'author': 'ada'},
    }));
  }

  void delete(Json i) {
    lists['media']!.remove(i);
    out.add({'type': 'messages', 'group': 'g'});
  }
}

class _Store extends Fake implements GuildStore {
  @override
  final _Guild guild = _Guild();
  final fetched = <String>[];
  final opened = <String>[];
  final jumped = <(String, String, int)>[];
  @override
  bool get isHome => false;
  @override
  String? serverId = 's';
  @override
  Future<Uint8List?> attachmentBytes(Json a) async {
    fetched.add(a['id'] as String);
    return _png;
  }

  @override
  Future<void> openAttachment(Json a, {bool share = false}) async => opened.add('${a['file_name']}${share ? ' shared' : ''}');
  @override
  Future<void> jumpToMessage(String group, String author, int sentAt, {String? server}) async => jumped.add((group, author, sentAt));
  @override
  void showNotice(String text) => fail(text);
  @override
  void addListener(VoidCallback listener) {}
  @override
  void removeListener(VoidCallback listener) {}
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  setUpAll(() async {
    // The test font is twice as wide.
    final fonts = '${Platform.environment['FLUTTER_ROOT']}/bin/cache/artifacts/material_fonts';
    await (FontLoader('Roboto')..addFont(Future.value(ByteData.sublistView(File('$fonts/Roboto-Regular.ttf').readAsBytesSync())))).load();
  });

  Future<_Store> open(WidgetTester tester) async {
    tester.view.physicalSize = const Size(1080, 2000);
    tester.view.devicePixelRatio = 2.7;
    addTearDown(tester.view.reset);
    final store = _Store();
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: Builder(
        builder: (context) => Scaffold(body: TextButton(onPressed: () => showChatMedia(context, store, 'g', 'general'), child: const Text('open'))),
      ),
    ));
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    expect(find.text('Photos, Files and Links'), findsOneWidget);
    return store;
  }

  Finder square(Json i) => find.byKey(ValueKey('media-${i['sent_at']}-0'));
  MediaViewerState viewer(WidgetTester tester) => tester.state<MediaViewerState>(find.byType(MediaViewer));

  testWidgets('pictures by month, only those on screen fetched, and more as it scrolls', (tester) async {
    final store = await open(tester);
    final all = store.guild.lists['media']!;
    expect(square(all[0]), findsOneWidget);
    expect(store.fetched.length, lessThan(60), reason: 'not all hundred');
    expect(store.guild.asked.where((a) => a.$1 == 'chat_media').length, 1);
    // A hundred days back are in at least three months.
    final end = find.byKey(const ValueKey('chat-media-end'));
    await tester.scrollUntilVisible(end, 600, scrollable: find.descendant(of: find.byType(ListView), matching: find.byType(Scrollable)));
    expect(find.text("That's all this device has. Anything older isn't on it."), findsOneWidget);
    expect(square(all[99]), findsOneWidget);
    expect(store.guild.asked.where((a) => a.$1 == 'chat_media').length, 3);
  });

  testWidgets('the viewer goes through the list, and what’s deleted leaves both', (tester) async {
    final store = await open(tester);
    final all = [...store.guild.lists['media']!];
    await tester.tap(square(all[1]));
    await tester.pumpAndSettle();
    expect((viewer(tester).index, viewer(tester).items.length), (1, 40));
    expect(viewer(tester).item.name, 'owl 2.png');
    viewer(tester).go(2);
    await tester.pumpAndSettle();
    expect(viewer(tester).item.name, 'owl 3.png', reason: 'on to an older one');

    store.guild.delete(all[2]);
    // Rested since it was read.
    await tester.pump(const Duration(milliseconds: 1100));
    await tester.pumpAndSettle();
    expect((viewer(tester).item.name, viewer(tester).items.length), ('owl 4.png', 40 - 1), reason: 'the next in its place');
    // One gone before it: the one shown stays.
    store.guild.delete(all[0]);
    await tester.pump(const Duration(milliseconds: 1100));
    await tester.pumpAndSettle();
    expect((viewer(tester).item.name, viewer(tester).index), ('owl 4.png', 1));

    // Near the end of what's been read, it reads on.
    for (var n = viewer(tester).index; n < 36; n++) {
      viewer(tester).go(n + 1);
      await tester.pumpAndSettle();
    }
    expect(viewer(tester).items.length, greaterThan(40));
    viewer(tester).close();
    await tester.pumpAndSettle();
    expect((square(all[0]).evaluate().length, square(all[2]).evaluate().length, square(all[1]).evaluate().length), (0, 0, 1));
  });

  testWidgets('a page that fails says so, not that it’s the end, and a tap goes on', (tester) async {
    final store = await open(tester);
    final all = store.guild.lists['media']!;
    int asked() => store.guild.asked.where((a) => a.$1 == 'chat_media').length;
    store.guild.down = true;
    final failed = find.byKey(const ValueKey('chat-media-failed'));
    await tester.scrollUntilVisible(failed, 600, scrollable: find.descendant(of: find.byType(ListView), matching: find.byType(Scrollable)));
    await tester.pumpAndSettle();
    expect(find.text("Couldn't load the rest. Tap to try again."), findsOneWidget);
    expect(find.byKey(const ValueKey('chat-media-end')), findsNothing);
    expect(asked(), 2, reason: 'not over and over');
    await tester.tap(failed);
    await tester.pumpAndSettle();
    expect((failed.evaluate().length, asked()), (1, 3), reason: 'still down');
    store.guild.down = false;
    await tester.tap(failed);
    await tester.pumpAndSettle();
    expect(failed, findsNothing);
    await tester.scrollUntilVisible(square(all[99]), 600, scrollable: find.descendant(of: find.byType(ListView), matching: find.byType(Scrollable)));
    expect(square(all[99]), findsOneWidget, reason: 'nothing left out');
  });

  testWidgets('a photo alone in its row has its own name for a screen reader', (tester) async {
    final names = tester.ensureSemantics();
    final store = await open(tester);
    store.guild.lists['media']!.removeRange(1, 100);
    store.guild.out.add({'type': 'messages', 'group': 'g'});
    await tester.pump(const Duration(milliseconds: 1100));
    await tester.pumpAndSettle();
    final one = square(store.guild.lists['media']!.single);
    final shown = tester.getSemantics(find.descendant(of: one, matching: find.byType(GestureDetector)).first);
    expect(shown.label, contains('owl 1.png'));
    expect(shown.rect.size.width, lessThan(tester.getSize(find.byType(ListView)).width / 2), reason: 'the square, not the row');
    names.dispose();
  });

  testWidgets('large text: a file still says when it came', (tester) async {
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await open(tester);
    await tester.ensureVisible(find.byKey(const ValueKey('chat-media-files')));
    await tester.tap(find.byKey(const ValueKey('chat-media-files')));
    await tester.pumpAndSettle();
    final line = tester.renderObject<RenderParagraph>(find.descendant(of: find.textContaining('12 KB · Ada · Today at '), matching: find.byType(RichText)));
    expect(line.didExceedMaxLines, isFalse);
  });

  testWidgets('files, links and nothing; and where each goes', (tester) async {
    final store = await open(tester);
    await tester.tap(find.byKey(const ValueKey('chat-media-files')));
    await tester.pumpAndSettle();
    expect(find.textContaining('12 KB · Ada · Today at '), findsOneWidget);
    await tester.tap(find.text('notes.pdf'));
    await tester.pumpAndSettle();
    await tester.longPress(find.text('notes.pdf'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Share'));
    await tester.pumpAndSettle();
    expect(store.opened, ['notes.pdf', 'notes.pdf shared']);
    await tester.longPress(find.text('notes.pdf'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Forward'));
    await tester.pumpAndSettle();
    expect(find.text('Forward to'), findsOneWidget);
    await tester.pageBack();
    await tester.pumpAndSettle();

    await tester.ensureVisible(find.byKey(const ValueKey('chat-media-audio')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('chat-media-audio')));
    await tester.pumpAndSettle();
    expect(find.text('No voice messages or other audio'), findsOneWidget);

    await tester.tap(find.byKey(const ValueKey('chat-media-links')));
    await tester.pumpAndSettle();
    expect(find.textContaining('example.org · Ada · Today at '), findsOneWidget);
    await tester.tap(find.byTooltip('More'));
    await tester.pumpAndSettle();
    expect(find.text('Forward'), findsNothing, reason: 'where core says');
    await tester.tap(find.text('Go to Message'));
    await tester.pumpAndSettle();
    expect(store.jumped, [('g', 'ada', _now)]);
    expect(find.text('open'), findsOneWidget, reason: 'back in the chat');
  });
}
