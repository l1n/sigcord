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
import 'package:signal_guilds/cards.dart';
import 'package:signal_guilds/chat_style.dart';
import 'package:signal_guilds/chat_style_page.dart';
import 'package:signal_guilds/jump.dart' show NewDivider;
import 'package:signal_guilds/messages.dart';
import 'package:signal_guilds/native.dart' show Guild, NativeError;
import 'package:signal_guilds/scheduled.dart' show SendButton;
import 'package:signal_guilds/skin.dart';
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/system_bars.dart';
import 'package:signal_guilds/theme.dart';
import 'package:signal_guilds/trays.dart';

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

  Future<void> show(WidgetTester tester, Widget body, {double text = 1, double wide = 600, double high = 2600}) async {
    tester.view.physicalSize = Size(wide, high);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      builder: (context, child) => MediaQuery(data: MediaQuery.of(context).copyWith(textScaler: TextScaler.linear(text)), child: child!),
      // Not what the keyboard makes lower: the chat's own is.
      home: Scaffold(resizeToAvoidBottomInset: false, body: body),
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

  testWidgets('every word of a message can be read on the hardest wallpaper, in every theme, on cards and off them', (tester) async {
    final photo = hardPhoto();
    core.call('set_wallpaper_photo', {'place': chat(), 'path': photo.path, 'width': 400, 'height': 800});
    core.call('set_chat_color', {'place': chat(), 'color': {'kind': 'preset', 'id': 'crimson'}});
    final styles = ChatStyles.of(store);
    for (final (p, dim) in [for (final p in palettes) for (final dim in [true, false]) (p, dim)]) {
      Palette.wear(p);
      core.call('set_wallpaper_switch', {'place': chat(), 'which': 'dim', 'on': dim});
      styles.show(store.group, await styles.read(store.group));
      expect(Palette.onPaper, isTrue);
      CardRow? card() => dim ? null : CardRow(run: RunWidth(), first: true, last: true);
      await show(
          tester,
          ChatWallpaper(
              store: store,
              child: SingleChildScrollView(
                  child: Column(children: [
            const NewDivider(),
            const ImportedDivider(),
            CallLine(call: const {'text': 'Missed voice call', 'state': 'missed'}, sentAt: 1765800000000),
            MessageTile(store: store, msg: msg({'author_color': 0x203040, 'edited': true}), grouped: false, card: card()),
            MessageTile(store: store, msg: msg({'is_me': true, 'author_name': 'Me'}), grouped: false, card: card()),
            MessageTile(store: store, msg: msg({'deleted': true, 'quote': {'author': 'bo', 'author_name': 'Bo', 'text': 'earlier'}}), grouped: false, card: card()),
            MessageTile(store: store, msg: msg({'sending': {'stage': 'sending'}}), grouped: true, card: card()),
            MessageTile(store: store, msg: msg({'mentions_me': true}), grouped: false, card: card()),
          ]))));
      expect(Palette.onPaper, isTrue);
      expect(find.byType(CardPart), dim ? findsNothing : findsNWidgets(5));
      final look = core.call('chat_look', {'group': store.group, 'theme': lookTheme()}) as Json;
      // Core's hardest ground: on a card or a wash there, whichever's worse.
      final worst = Color(0xFF000000 | ((look['ground'] as Json)['worst'] as int));
      final words = _words(tester, find.byType(SingleChildScrollView));
      expect(words.length, greaterThan(25));
      for (final (text, ink, own) in words) {
        if (ink.a == 0) continue; // A spoiler that's hidden.
        // "NEW" is white on its own red, and an avatar's letter is on the
        // avatar.
        if (text == 'NEW' || text.length == 1) continue;
        expect(ink.a, 1.0, reason: '"$text" is see-through in ${p.id}');
        expect(_contrast(ink, own == null ? worst : Color.alphaBlend(own, worst)), greaterThanOrEqualTo(own == null ? 4.5 : 3.0), reason: '"$text" in ${p.id}, dim: $dim');
      }
      // Faded, they couldn't be.
      expect(tester.widgetList<Opacity>(find.descendant(of: find.byType(SingleChildScrollView), matching: find.byType(Opacity))).every((o) => o.opacity == 1), isTrue);
    }
    // Another chat, with none: the theme's own again.
    styles.show('another', null);
    expect(Palette.current, same(Palette.theme));
  });

  /// Where the open chat is, as home.dart has it.
  Widget screen({required Widget body, Shows shows = Shows.wallpaper}) => ChatWallpaper(
      store: store, shows: shows, child: Scaffold(appBar: AppBar(title: const Text('general')), body: body));

  testWidgets('its wallpaper is behind the whole screen, and what is beside it takes its colour', (tester) async {
    final styles = ChatStyles.of(store);
    late Surfaces here, list;
    final trays = GlobalKey<TraysState>();
    Widget all(Shows shows) => Trays(
        key: trays,
        left: Builder(builder: (c) {
          list = Palette.on(c);
          return const SizedBox();
        }),
        child: screen(
            shows: shows,
            body: Builder(builder: (c) {
              here = Palette.on(c);
              return const SizedBox.expand();
            })));
    Color bar() => tester.widget<Material>(find.descendant(of: find.byType(AppBar), matching: find.byType(Material)).first).color!;
    Color ground() => tester.widget<Material>(find.descendant(of: find.byType(ChatWallpaper), matching: find.byType(Material)).first).color!;

    // With none it's all the theme's, as it was.
    await show(tester, all(Shows.wallpaper));
    expect((bar(), ground()), (Palette.theme.chat, Palette.theme.chat));
    expect(here, same(Palette.themes));
    expect((here.bar, here.card, here.sidebar, here.wash(Palette.accent, 0x33)), (null, null, Palette.theme.sidebar, Palette.accent.withAlpha(0x33)));

    core.call('set_wallpaper', {'place': chat(), 'paper': {'kind': 'preset', 'id': 'aqua'}});
    final look = await styles.read(store.group);
    styles.show(store.group, look);
    await tester.pumpAndSettle();
    final skin = look!['skin'] as Json;
    expect(tester.getSize(find.descendant(of: find.byType(Wallpaper), matching: find.byType(DecoratedBox))), const Size(600, 2600));
    expect((bar(), ground()), (Color(skin['bar'] as int), Colors.transparent));
    expect(here.sidebar, Color((skin['over'] as Json)['sidebar'] as int));
    trays.currentState!.openDrawer();
    await tester.pumpAndSettle();
    expect(list.sidebar, Color((skin['beside'] as Json)['sidebar'] as int));
    expect(list.bar, isNull);

    // A forum's list is beside it.
    await show(tester, all(Shows.tints));
    expect(find.descendant(of: find.byType(Wallpaper), matching: find.byType(DecoratedBox)), findsNothing);
    expect((bar(), ground()), (Color((skin['beside'] as Json)['chat'] as int), Color((skin['beside'] as Json)['chat'] as int)));

    // A sheet over it is the theme's.
    late Surfaces sheet;
    unawaited(showModalBottomSheet<void>(
        context: tester.element(find.byType(AppBar)),
        builder: (c) {
          sheet = Palette.on(c);
          return const SizedBox(height: 100);
        }));
    await tester.pumpAndSettle();
    expect(sheet, same(Palette.themes));
  });

  testWidgets("it goes on under Android's lower bar, while the chat is what's showing", variant: TargetPlatformVariant.only(TargetPlatform.android),
      (tester) async {
    tester.view.physicalSize = const Size(400, 800);
    tester.view.devicePixelRatio = 1;
    tester.view.padding = tester.view.viewPadding = const FakeViewPadding(top: 24, bottom: 48);
    addTearDown(tester.view.reset);
    final nav = GlobalKey<NavigatorState>();
    Widget body(Key k) => Scaffold(body: SafeArea(top: false, child: SizedBox.expand(key: k)));
    await tester.pumpWidget(MaterialApp(
      navigatorKey: nav,
      theme: buildTheme(),
      builder: (context, child) => SystemBars(child: child!),
      home: ChatBars(child: ChatWallpaper(store: store, child: body(const Key('chat')))),
    ));
    // Where the screen ends, where its own things do, and the strip's colour.
    (double, double, Color) bar(Finder screen, Key inside) => (
          tester.getRect(screen).bottom,
          tester.getRect(find.byKey(inside)).bottom,
          tester.widget<ColoredBox>(find.descendant(of: find.byType(SystemBars), matching: find.byType(ColoredBox)).first).color
        );
    final (chat, words) = (find.byType(ChatWallpaper, skipOffstage: false), const Key('chat'));
    final theme = tester.widget<MaterialApp>(find.byType(MaterialApp)).theme!.scaffoldBackgroundColor;
    expect(bar(chat, words), (752, 752, theme));

    core.call('set_wallpaper', {'place': 'chat:${store.group}', 'paper': {'kind': 'preset', 'id': 'aqua'}});
    final styles = ChatStyles.of(store);
    styles.show(store.group, await styles.read(store.group));
    await tester.pumpAndSettle();
    final tint = Palette.surfaces(Ground.beside).chat;
    expect(tint, isNot(theme));
    expect(bar(chat, words), (800, 752, tint));
    // A menu over it leaves it so; another screen is as it ever was.
    showModalBottomSheet<void>(context: nav.currentContext!, builder: (_) => const SizedBox(height: 100));
    await tester.pumpAndSettle();
    expect(bar(chat, words), (800, 752, tint));
    nav.currentState!.pop();
    await tester.pumpAndSettle();
    nav.currentState!.push(MaterialPageRoute<void>(builder: (_) => body(const Key('page'))));
    await tester.pumpAndSettle();
    expect(bar(find.byType(Scaffold), const Key('page')), (752, 752, theme));
    nav.currentState!.pop();
    await tester.pumpAndSettle();
    expect(bar(chat, words), (800, 752, tint));
    styles.show(store.group, null);
    await tester.pumpAndSettle();
    expect(bar(chat, words), (752, 752, theme));
  });

  testWidgets('a run of messages is on one card, as wide as its widest', (tester) async {
    core.call('set_wallpaper', {'place': chat(), 'paper': {'kind': 'preset', 'id': 'aqua'}});
    core.call('set_wallpaper_switch', {'place': chat(), 'which': 'dim', 'on': false});
    final styles = ChatStyles.of(store);
    styles.show(store.group, await styles.read(store.group));
    Json says(int n, String text, {bool goesOn = false}) => msg({
          'sent_at': n,
          'grouped': goesOn,
          'spans': [
            {'segment': {'t': 'text', 'text': text}}
          ]
        });
    final msgs = [says(1, 'Hello'), says(2, 'A good deal longer than others', goesOn: true), says(3, 'Bye', goesOn: true), says(4, 'Another')];
    final cards = Cards();
    Widget list(int from) => ChatWallpaper(
        store: store,
        child: ListView(children: [
          for (var i = from; i < msgs.length; i++)
            MessageTile(key: ValueKey(i), store: store, msg: msgs[i], grouped: msgs[i]['grouped'] == true, card: cards.row(msgs, i, (j) => msgs[j]['grouped'] == true)),
        ]));
    RenderCardPart part(int i) => tester.renderObject(find.descendant(of: find.byKey(ValueKey(i)), matching: find.byType(CardPart)));
    await show(tester, list(2));
    final alone = part(2).card.width;
    await show(tester, list(0));
    final wide = part(1).card.width;
    expect([for (var i = 0; i < 3; i++) part(i).card.width], everyElement(wide));
    expect(wide, greaterThan(alone));
    expect(wide, lessThan(600 - 2 * CardPart.side), reason: 'no wider than its words');
    expect(part(3).card.width, lessThan(wide));
    double top(int i) => tester.getTopLeft(find.byKey(ValueKey(i))).dy + part(i).card.top;
    double bottom(int i) => tester.getTopLeft(find.byKey(ValueKey(i))).dy + part(i).card.bottom;
    expect([bottom(0), bottom(1)], [top(1), top(2)], reason: 'one card, with no gaps');
    expect(top(3) - bottom(2), CardPart.gap);
    // And what's scrolled away doesn't pull it in.
    await show(tester, list(2));
    expect(part(2).card.width, wide);
  });

  testWidgets('no line shows where one part of a card meets the next', (tester) async {
    final (run, shot) = (RunWidth(), GlobalKey());
    // Scrolled to between two pixels, as a list is.
    await show(
        tester,
        RepaintBoundary(
          key: shot,
          child: ColoredBox(
            color: Colors.white,
            child: Column(children: [
              const SizedBox(height: 10.4),
              for (var i = 0; i < 3; i++)
                CardPart(row: CardRow(run: run, first: i == 0, last: i == 2), color: const Color(0x80000000), tint: const Color(0x20ff0000), child: const SizedBox(width: 100, height: 40.3)),
            ]),
          ),
        ));
    final image = await tester.runAsync(() => (shot.currentContext!.findRenderObject()! as RenderRepaintBoundary).toImage());
    final data = await tester.runAsync(() => image!.toByteData());
    int at(int y) => data!.getUint32((y * image!.width + 60) * 4);
    expect({for (var y = 22; y < 135; y++) at(y)}, hasLength(1));
    expect(at(22), isNot(at(2)));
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
    // A forum: it's in its colours, but nowhere a wallpaper is drawn.
    await show(tester, ChatWallpaper(store: store, shows: Shows.tints, child: const SizedBox()));
    styles.show('a forum', look);
    await tester.pumpAndSettle();
    expect(Palette.onPaper, isTrue);
    expect(styles.photo.image, isNull);
    // No chat at all.
    await show(tester, ChatWallpaper(store: store, shows: Shows.nothing, child: const SizedBox()));
    expect(Palette.onPaper, isFalse);
  });

  testWidgets('going back to a chat shows its photo at once', (tester) async {
    final styles = ChatStyles.of(store);
    final patience = WallpaperPhoto.wait;
    WallpaperPhoto.wait = const Duration(minutes: 2);
    addTearDown(() => WallpaperPhoto.wait = patience);
    core.call('set_wallpaper_photo', {'place': chat(), 'path': hardPhoto().path, 'width': 400, 'height': 800});
    await show(tester, ChatWallpaper(store: store, child: const SizedBox()));
    final look = await styles.read(store.group);
    await tester.runAsync(() => styles.ready(look));
    styles.show(store.group, look);
    final first = styles.photo.image;
    expect(first, isNotNull, reason: "it was waited for");
    styles.show('another', null);
    expect(styles.photo.image, isNull);
    styles.show(store.group, look);
    expect(styles.photo.image, same(first), reason: 'kept');
    await show(tester, const SizedBox());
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

  testWidgets('the wallpaper stays put as the keyboard comes, and the list keeps its state', (tester) async {
    final list = GlobalKey();
    Widget chatOf() => screen(body: ListView(key: list, children: const [SizedBox(height: 5000)]));
    await show(tester, chatOf());
    final before = list.currentState;
    expect(find.descendant(of: find.byType(Wallpaper), matching: find.byType(DecoratedBox)), findsNothing);
    final styles = ChatStyles.of(store);
    core.call('set_wallpaper', {'place': chat(), 'paper': {'kind': 'preset', 'id': (((page()['papers'] as List)[4] as Json)['pick'] as Json)['id']}});
    styles.show(store.group, await styles.read(store.group));
    await tester.pumpAndSettle();
    final paper = find.descendant(of: find.byType(Wallpaper), matching: find.byType(DecoratedBox));
    const all = Rect.fromLTWH(0, 0, 600, 2600);
    expect(tester.getRect(paper), all);
    tester.view.viewInsets = const FakeViewPadding(bottom: 900);
    await tester.pumpAndSettle();
    expect(tester.getRect(paper), all);
    expect(tester.getRect(find.byKey(list)).bottom, 1700);
    expect(list.currentState, same(before));
  });

  testWidgets('a color and a wallpaper are chosen, and reset once asked', (tester) async {
    await show(tester, ChatStylePage(store: store, place: chat()));
    expect(find.text('Same as all chats'), findsOneWidget);
    await tap(tester, key('color-3'));
    expect((page()['colors'] as List)[3]['on'], isTrue);
    await tap(tester, key('paper-5'));
    expect((page()['papers'] as List)[5]['on'], isTrue);
    // What off does is said.
    expect(find.textContaining('see-through cards'), findsOneWidget);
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
    bool ready() => tester.widget<Opacity>(find.descendant(of: key('wallpaper-photo'), matching: find.byType(Opacity)).first).opacity == 1;
    await pumpUntil(tester, ready, 'the picker');
    await tap(tester, key('wallpaper-photo'));
    expect((page('')['photo'] as Json)['id'], isNotNull);
    expect(tester.widgetList<Text>(find.byType(Text)).where((t) => t.style?.color == Palette.danger), isEmpty);
    expect(photo.existsSync(), isTrue, reason: 'only a copy of our own would be taken away');
    // It's in the preview and its swatch as soon as it's read, with nothing
    // else to draw the page again.
    bool shown(Finder where) => tester.widgetList<RawImage>(find.descendant(of: where, matching: find.byType(RawImage))).any((i) => i.image != null);
    await pumpUntil(tester, () => shown(key('preview')) && shown(key('wallpaper-photo')), 'the photo');
    await tap(tester, key('wallpaper-blur'));
    expect((page('')['photo'] as Json)['blur'], isTrue);
  });

  testWidgets('a photo that couldn\'t be picked says why', (tester) async {
    var asked = 0;
    await show(tester, ChatStylePage(store: store, place: '', pick: () async => throw 'No room for copy ${++asked}'));
    await tap(tester, key('wallpaper-photo'));
    expect(find.text('No room for copy 1'), findsOneWidget);
    // It can be tried again.
    await tap(tester, key('wallpaper-photo'));
    expect(asked, 2);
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

  testWidgets('each swatch has its name, and the preview stays while they scroll', (tester) async {
    core.call('set_wallpaper', {'place': chat(), 'paper': {'kind': 'preset', 'id': 'aqua'}});
    // A small phone, one in the largest text, and one on its side.
    for (final (wide, high, text) in [(320.0, 568.0, 1.0), (360.0, 640.0, 3.0), (740.0, 360.0, 1.0)]) {
      await show(tester, const SizedBox());
      await show(tester, ChatStylePage(store: store, place: chat()), wide: wide, high: high, text: text);
      expect(tester.takeException(), isNull, reason: '$wide × $high, $text');
      final p = page();
      final preview = tester.getRect(key('preview'));
      for (final (k, name) in [('paper-3', ((p['papers'] as List)[3] as Json)['name']), ('color-5', ((p['colors'] as List)[5] as Json)['name'])]) {
        await tester.scrollUntilVisible(key(k), 120, scrollable: find.descendant(of: key('choices'), matching: find.byType(Scrollable)));
        expect(find.descendant(of: key(k), matching: find.text(name as String)), findsOneWidget);
        expect(tester.getRect(key('preview')), preview, reason: 'it stays');
        expect(tester.getRect(key(k)).overlaps(preview), isFalse);
      }
      expect(tester.takeException(), isNull, reason: '$wide × $high, $text');
      // The preview is a chat with that wallpaper: its header and composer.
      expect(find.descendant(of: key('preview'), matching: find.byType(MineIcon)), findsOneWidget);
      expect(find.descendant(of: key('preview'), matching: find.text(p['hint'] as String)), findsOneWidget);
    }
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
