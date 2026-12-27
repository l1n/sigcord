// Chat colours and wallpapers on the phone (docs/design/chat-colours.md):
// what's in a message can be read on the hardest wallpaper there is, our
// name and Send take the chat's colour, the wallpaper stays put, and the
// page chooses, makes and resets. Everything's asked of core's own demo.
import 'dart:async';
import 'dart:io';
import 'dart:math' as math;
import 'dart:typed_data';

import 'package:flutter/rendering.dart';
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/attachments.dart' show PickedFile;
import 'package:signal_guilds/chat_style.dart';
import 'package:signal_guilds/chat_style_page.dart';
import 'package:signal_guilds/jump.dart' show NewDivider;
import 'package:signal_guilds/messages.dart';
import 'package:signal_guilds/native.dart' show Guild, NativeError;
import 'package:signal_guilds/scheduled.dart' show SendButton;
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';

import 'core_demo.dart';
import 'pump_until.dart';

class _Guild extends Fake implements Guild {
  _Guild(this.core);
  final CoreDemo core;
  final _changes = StreamController<Json>.broadcast();

  @override
  Stream<Json> get changes => _changes.stream;

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async {
    final Object? out;
    try {
      out = core.call(method, params);
    } on StateError catch (e) {
      throw NativeError(e.message.split(': ').skip(1).join(': '));
    }
    // As core says it.
    if (RegExp('^(set_chat|set_wall|reset_chat|save_color\$|delete_color\$|duplicate_color)').hasMatch(method)) _changes.add({'type': 'chat_style'});
    return out;
  }
}

class _Store extends Fake implements GuildStore {
  _Store(CoreDemo core)
      : guild = _Guild(core),
        group = core.channel('general');
  @override
  final _Guild guild;
  @override
  final String group;
  var drawn = 0;
  @override
  void restyled() => drawn++;
  @override
  String? get serverId => 's';
  @override
  bool get isHome => false;
  @override
  int? actionsFor;
  @override
  List<Json> get emoji => const [];
  @override
  Json? get channel => {'group': group, 'kind': 'text', 'name': 'general', 'can_send': true};
  @override
  List<Json> attachmentsOf(Json msg) => const [];
  @override
  List<Json>? segmentsOf(String text) => null;
  @override
  Future<Uint8List?> avatarOf(String aci) async => null;
}

double _light(Color c) {
  double ch(double v) => v <= 0.04045 ? v / 12.92 : math.pow((v + 0.055) / 1.055, 2.4).toDouble();
  return 0.2126 * ch(c.r) + 0.7152 * ch(c.g) + 0.0722 * ch(c.b);
}

double _contrast(Color a, Color b) {
  final (x, y) = (_light(a) + 0.05, _light(b) + 0.05);
  return math.max(x, y) / math.min(x, y);
}

/// Every run of words drawn under [root], with its colour and what it's on
/// where that's its own.
List<(String, Color, Color?)> _words(WidgetTester tester, Finder root) {
  final out = <(String, Color, Color?)>[];
  for (final p in tester.renderObjectList<RenderParagraph>(find.descendant(of: root, matching: find.byType(RichText), matchRoot: true))) {
    void walk(InlineSpan s, TextStyle style) {
      final here = style.merge(s.style);
      if (s is! TextSpan) return;
      if ((s.text ?? '').trim().isNotEmpty) out.add((s.text!, here.color!, here.backgroundColor));
      for (final c in s.children ?? const <InlineSpan>[]) {
        walk(c, here);
      }
    }

    walk(p.text, const TextStyle());
  }
  return out;
}

void main() {
  late CoreDemo core;
  late _Store store;
  late Directory dir;

  setUp(() {
    dir = Directory.systemTemp.createTempSync('sg-chat-style-');
    core = CoreDemo.start();
    store = _Store(core);
  });
  tearDown(() {
    core.stop();
    dir.deleteSync(recursive: true);
    Palette.wear(defaultPalette);
  });

  Finder key(String k) => find.byKey(ValueKey(k));
  String chat() => 'chat:${store.group}';
  Json page([String? place]) => core.call('chat_style_page', {'place': place ?? chat(), 'theme': lookTheme()}) as Json;

  Future<void> show(WidgetTester tester, Widget body, {double text = 1, double wide = 600}) async {
    tester.view.physicalSize = Size(wide, 2600);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      builder: (context, child) => MediaQuery(data: MediaQuery.of(context).copyWith(textScaler: TextScaler.linear(text)), child: child!),
      home: Scaffold(body: body),
    ));
    await tester.pumpAndSettle();
  }

  Future<void> tap(WidgetTester tester, Finder f) async {
    await tester.ensureVisible(f);
    await tester.tap(f);
    await tester.pumpAndSettle();
  }

  Json msg(Map<String, dynamic> more) => {
        'group': store.group,
        'author': 'ada',
        'author_name': 'Ada',
        'sent_at': 1765800000000,
        'spans': [
          {'segment': {'t': 'text', 'text': 'Look at '}},
          {'segment': {'t': 'text', 'text': 'example.org'}, 'link': 'https://example.org'},
          {'segment': {'t': 'text', 'text': ' hidden'}, 'style': {'spoiler': true}},
          {'segment': {'t': 'text', 'text': ' @Ada'}, 'mention': 'ada'},
          {'segment': {'t': 'text', 'text': ' @Crew'}, 'group': 0},
        ],
        'group_mentions': [{'name': 'Crew', 'color': 0x1F3A5F}],
        ...more,
      };

  /// Half white and half black: hard in every theme.
  File hardPhoto() => File('${dir.path}/hard.png')..writeAsBytesSync(greyPng(64, (x, y) => y < 32 ? 255 : 0));

  testWidgets('every word of a message can be read on the hardest wallpaper, in every theme', (tester) async {
    final photo = hardPhoto();
    core.call('set_wallpaper_photo', {'place': chat(), 'path': photo.path, 'width': 400, 'height': 800});
    core.call('set_chat_color', {'place': chat(), 'color': {'kind': 'preset', 'id': 'crimson'}});
    final styles = ChatStyles.of(store);
    for (final p in palettes) {
      Palette.wear(p);
      styles.show(store.group, await styles.read(store.group));
      expect(Palette.onPaper, isTrue);
      await show(
          tester,
          ChatWallpaper(
              store: store,
              child: SingleChildScrollView(
                  child: Column(children: [
            const NewDivider(),
            const ImportedDivider(),
            MessageTile(store: store, msg: msg({'author_color': 0x203040, 'edited': true}), grouped: false),
            MessageTile(store: store, msg: msg({'is_me': true, 'author_name': 'Me'}), grouped: false),
            MessageTile(store: store, msg: msg({'deleted': true, 'quote': {'author': 'bo', 'author_name': 'Bo', 'text': 'earlier'}}), grouped: false),
            MessageTile(store: store, msg: msg({'sending': {'stage': 'sending'}}), grouped: true),
            MessageTile(store: store, msg: msg({'mentions_me': true}), grouped: false),
          ]))));
      expect(Palette.onPaper, isTrue);
      final look = core.call('chat_look', {'group': store.group, 'theme': lookTheme()}) as Json;
      final worst = Color(0xFF000000 | ((look['ground'] as Json)['worst'] as int));
      final words = _words(tester, find.byType(SingleChildScrollView));
      expect(words.length, greaterThan(25));
      for (final (text, ink, own) in words) {
        if (ink.a == 0) continue; // A spoiler that's hidden.
        // "NEW" is white on its own red, and a pill's words are on the pill.
        // An avatar's letter is on the avatar.
        if (text == 'NEW' || text.length == 1 || text.contains('@Ada')) continue;
        expect(ink.a, 1.0, reason: '"$text" is see-through in ${p.id}');
        if (own != null) expect(own.a, 1.0, reason: 'what "$text" is on, in ${p.id}');
        expect(_contrast(ink, own ?? worst), greaterThanOrEqualTo(own == null ? 4.5 : 3.0), reason: '"$text" in ${p.id}');
      }
      // Faded, they couldn't be.
      expect(tester.widgetList<Opacity>(find.descendant(of: find.byType(SingleChildScrollView), matching: find.byType(Opacity))).every((o) => o.opacity == 1), isTrue);
    }
    // Another chat, with none: the theme's own again.
    styles.show('another', null);
    expect(Palette.current, same(Palette.theme));
  });

  testWidgets("the app's words are for a wallpaper only while there is one", (tester) async {
    final styles = ChatStyles.of(store);
    core.call('set_wallpaper_photo', {'place': chat(), 'path': hardPhoto().path, 'width': 400, 'height': 800});
    Widget open() => ChatWallpaper(store: store, child: const SizedBox());
    final look = await styles.read(store.group);
    await show(tester, open());
    styles.show(store.group, look);
    expect(Palette.onPaper, isTrue, reason: 'at once: the chat comes in the next frame');
    await tester.pumpAndSettle();
    expect(Palette.onPaper, isTrue);
    await pumpUntil(tester, () => styles.photo.image != null, 'the photo');
    // The chat is closed, or the account's gone.
    await show(tester, const SizedBox());
    expect(Palette.onPaper, isFalse);
    expect(styles.photo.image, isNull);
    await show(tester, open());
    expect(Palette.onPaper, isTrue);
    // A forum: it has a look, but nowhere a wallpaper is drawn.
    await show(tester, const SizedBox());
    styles.show('a forum', look);
    await show(tester, const Text('posts'));
    expect(Palette.onPaper, isFalse);
  });

  testWidgets("ours is in the chat's colour, and a role's colour wins", (tester) async {
    final styles = ChatStyles.of(store);
    styles.show(store.group, await styles.read(store.group));
    expect(styles.nameOf(msg({'is_me': true})), isNull, reason: 'nothing chosen');
    core.call('set_chat_color', {'place': chat(), 'color': {'kind': 'preset', 'id': 'forest'}});
    await styles.again();
    expect(store.drawn, 1);
    final mine = styles.mine(store.group)!;
    expect(styles.nameOf(msg({'is_me': true})), Color(0xFF000000 | (mine['name'] as int)));
    expect(styles.nameOf(msg({})), isNull);
    expect(styles.mine('another'), isNull);

    Color name(int i) => tester
        .widgetList<RichText>(find.byType(RichText))
        .map((t) => t.text)
        .whereType<TextSpan>()
        .expand((s) => [s, ...?s.children?.whereType<TextSpan>()])
        .where((s) => s.text == 'Me $i' || s.toPlainText() == 'Me $i')
        .map((s) => s.style?.color)
        .nonNulls
        .first;
    await show(
        tester,
        Column(children: [
          MessageTile(store: store, msg: msg({'is_me': true, 'author_name': 'Me 1'}), grouped: false),
          MessageTile(store: store, msg: msg({'is_me': true, 'author_name': 'Me 2', 'author_color': 0xFF8800}), grouped: false),
          SendButton(onSend: () {}, mine: mine),
        ]));
    expect(name(1), Color(0xFF000000 | (mine['name'] as int)));
    expect(name(2), const Color(0xFFFF8800));
    expect(find.descendant(of: find.byType(SendButton), matching: find.byType(MineIcon)), findsOneWidget);
    expect(tester.getSize(find.byType(IconButton)), const Size(48, 48), reason: 'as big as the plain one: nothing moves');
  });

  testWidgets('the wallpaper stays put as its place gets lower, and the list keeps its state', (tester) async {
    final list = GlobalKey();
    Widget chatOf(double high) => Align(
        alignment: Alignment.topCenter,
        child: SizedBox(height: high, child: ChatWallpaper(store: store, child: ListView(key: list, children: const [SizedBox(height: 5000)]))));
    await show(tester, chatOf(900));
    final before = list.currentState;
    expect(find.descendant(of: find.byType(Wallpaper), matching: find.byType(DecoratedBox)), findsNothing);
    final styles = ChatStyles.of(store);
    core.call('set_wallpaper', {'place': chat(), 'paper': {'kind': 'preset', 'id': (((page()['papers'] as List)[4] as Json)['pick'] as Json)['id']}});
    styles.show(store.group, await styles.read(store.group));
    await tester.pumpAndSettle();
    final paper = find.descendant(of: find.byType(Wallpaper), matching: find.byType(DecoratedBox));
    final all = tester.getRect(paper);
    expect(all, const Rect.fromLTWH(0, 0, 600, 2600));
    await show(tester, chatOf(400));
    expect(tester.getRect(paper), all, reason: 'the keyboard came up');
    expect(tester.getRect(find.byType(Wallpaper)).height, 400);
    expect(list.currentState, same(before));
  });

  testWidgets('a color and a wallpaper are chosen, and reset once asked', (tester) async {
    await show(tester, ChatStylePage(store: store, place: chat()));
    expect(find.text('Same as all chats'), findsOneWidget);
    await tap(tester, key('color-3'));
    expect((page()['colors'] as List)[3]['on'], isTrue);
    await tap(tester, key('paper-5'));
    expect((page()['papers'] as List)[5]['on'], isTrue);
    expect(find.text('Dark mode dims wallpaper'), findsOneWidget);
    await tap(tester, key('wallpaper-dim'));
    expect((page()['switches'] as List).single['on'], isFalse);

    await tap(tester, key('reset-wallpaper'));
    expect((page()['papers'] as List)[5]['on'], isTrue, reason: 'asked first');
    await tap(tester, find.widgetWithText(FilledButton, 'Reset'));
    expect((page()['papers'] as List)[5]['on'], isFalse);
    expect(key('reset-wallpaper'), findsNothing);
    expect(key('reset-color'), findsOneWidget);
  });

  testWidgets('a photo becomes the wallpaper, and one that is no photo says why', (tester) async {
    final photo = hardPhoto();
    PickedFile picked(File f) => PickedFile(path: f.path, name: 'photo', mime: 'image/png', size: f.lengthSync());
    var next = File('${dir.path}/words.txt')..writeAsStringSync('no picture');
    await show(tester, ChatStylePage(store: store, place: '', pick: () async => picked(next)));
    await tap(tester, key('wallpaper-photo'));
    expect((page('')['photo'] as Json)['id'], isNull);
    expect(tester.widgetList<Text>(find.byType(Text)).where((t) => t.style?.color == Palette.danger), hasLength(1));
    next = photo;
    bool ready() => tester.widget<OutlinedButton>(key('wallpaper-photo')).enabled;
    await pumpUntil(tester, ready, 'the picker');
    await tap(tester, key('wallpaper-photo'));
    expect((page('')['photo'] as Json)['id'], isNotNull);
    expect(tester.widgetList<Text>(find.byType(Text)).where((t) => t.style?.color == Palette.danger), isEmpty);
    expect(photo.existsSync(), isTrue, reason: 'only a copy of our own would be taken away');
    await tap(tester, key('wallpaper-blur'));
    expect((page('')['photo'] as Json)['blur'], isTrue);
  });

  testWidgets("a color of one's own is made, changed and deleted", (tester) async {
    List<Json> own() => (page()['colors'] as List).cast<Json>().where((c) => (c['pick'] as Json)['kind'] == 'custom').toList();
    await show(tester, ChatStylePage(store: store, place: chat()));
    await tap(tester, key('color-new'));
    await tap(tester, find.text('Gradient'));
    await tester.drag(key('slide-Hue'), const Offset(80, 0));
    await tester.pumpAndSettle();
    await tap(tester, key('color-save'));
    final made = own().single;
    expect(made['on'], isTrue);
    final ramp = made['ramp'] as Json;
    expect(ramp['from'], isNot(ramp['to']));

    await tap(tester, key('color-edit'));
    await tap(tester, find.text('Solid'));
    await tap(tester, key('color-save'));
    final now = own().single['ramp'] as Json;
    expect(now['from'], now['to']);

    await tap(tester, key('color-delete'));
    await tap(tester, find.widgetWithText(FilledButton, 'Delete'));
    expect(own(), isEmpty);
  });

  testWidgets('it fits in very large text', (tester) async {
    await show(tester, ChatStylePage(store: store, place: chat()), text: 3, wide: 400);
    expect(tester.takeException(), isNull);
    await show(tester, ColorEditorPage(store: store, place: chat(), draft: core.call('color_draft') as Json), text: 2, wide: 400);
    await tap(tester, find.text('Gradient'));
    expect(tester.takeException(), isNull);
    double high(String t) => tester.getSize(find.text(t)).height;
    expect(high('Solid'), greaterThan(30));
    for (final t in ['Gradient', 'First color', 'Second color']) {
      expect(high(t), high('Solid'), reason: '"$t" is on one line');
    }
  });
}
