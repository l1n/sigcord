// A post from Discord as the phone draws it (docs/design/bridges-markdown.md):
// core's blocks, each with its own spans, on core's demo, whose bridge posts
// guild_core::demo::DISCORD_POSTS. Every sentence is made up.
//
// SG_POST_PICTURES=<folder> also draws them there, in a phone's typeface.
import 'dart:async';
import 'dart:io';
import 'dart:typed_data' show ByteData;
import 'dart:ui' as ui;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph, RenderRepaintBoundary;
import 'package:flutter/services.dart' show FontLoader, MethodChannel, SystemChannels;
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/messages.dart' show MessageTile;
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/rich.dart';
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/text_blocks.dart' show blocksOf;
import 'package:signal_guilds/theme.dart';

import 'core_demo.dart';

class _Guild extends Fake implements Guild {
  _Guild(this.core);
  final CoreDemo core;
  @override
  Stream<Json> get changes => const Stream.empty();
  @override
  Future<dynamic> call(String method, [Json params = const {}]) async => core.call(method, params);
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final pictures = Platform.environment['SG_POST_PICTURES'];
  late CoreDemo core;
  late GuildStore store;
  late List<Json> posts;

  setUpAll(() async {
    if (pictures == null) return;
    // A test draws text in squares; these are what a phone has.
    final fonts = '${File(Platform.resolvedExecutable).parent.parent.parent.parent.path}/artifacts/material_fonts';
    Future<void> load(String family, List<String> files) async {
      final l = FontLoader(family);
      for (final f in files) {
        l.addFont(File(f).readAsBytes().then(ByteData.sublistView));
      }
      await l.load();
    }

    await load('Roboto', [for (final w in ['Regular', 'Italic', 'Medium', 'Bold', 'BoldItalic']) '$fonts/Roboto-$w.ttf']);
    await load('monospace', ['/System/Library/Fonts/Menlo.ttc']);
    await load('MaterialIcons', ['$fonts/MaterialIcons-Regular.otf']);
  });

  setUp(() {
    core = CoreDemo.start();
    store = GuildStore(_Guild(core));
    final memes = core.channel('memes');
    final sent = (core.call('demo_discord_posts', {'group': memes}) as List).cast<int>();
    List<Json> here() => [
          for (final m in (core.call('messages', {'group': memes, 'limit': 50}) as List).cast<Json>())
            if (sent.contains(m['sent_at'])) m
        ];
    for (var i = 0; here().length < sent.length; i++) {
      if (i > 2000) throw StateError('they never came');
      sleep(const Duration(milliseconds: 5));
    }
    posts = here();
  });
  tearDown(() => core.stop());

  final film = GlobalKey();
  Future<void> show(WidgetTester tester, Widget child, {double text = 1, double width = 380}) async {
    tester.view.devicePixelRatio = 2;
    tester.view.physicalSize = Size(width * 2, 3400);
    addTearDown(tester.view.reset);
    await tester.pumpWidget(RepaintBoundary(
      key: film,
      child: MaterialApp(
        debugShowCheckedModeBanner: false,
        theme: buildTheme(),
        home: MediaQuery(
          data: MediaQueryData(size: Size(width, 1700), devicePixelRatio: 2, textScaler: TextScaler.linear(text)),
          child: Scaffold(body: SingleChildScrollView(child: child)),
        ),
      ),
    ));
    await tester.pump(const Duration(milliseconds: 50));
  }

  Widget drawn(Json m) => MessageText(
        store: store,
        spans: (m['spans'] as List).cast<Json>(),
        rightToLeft: ((m['right_to_left'] as List?) ?? const []).cast<bool>(),
        blocks: blocksOf(m),
      );

  Json post(String words) => posts.firstWhere((m) => '${m['body']}'.contains(words));

  /// The paragraph with [words], and the place of [words] in it.
  (RenderParagraph, Rect) at(WidgetTester tester, String words) {
    for (final p in tester.renderObjectList<RenderParagraph>(find.byType(RichText))) {
      final from = p.text.toPlainText(includeSemanticsLabels: false).indexOf(words);
      if (from < 0) continue;
      final box = p.getBoxesForSelection(TextSelection(baseOffset: from, extentOffset: from + words.length)).first;
      return (p, box.toRect().shift(p.localToGlobal(Offset.zero)));
    }
    throw TestFailure('no $words');
  }

  TextStyle styleOf(WidgetTester tester, String words) {
    TextStyle? found;
    void look(InlineSpan s, TextStyle over) {
      if (s is! TextSpan) return;
      final st = over.merge(s.style);
      if (s.text?.contains(words) ?? false) found ??= st;
      for (final c in s.children ?? const <InlineSpan>[]) {
        look(c, st);
      }
    }

    look(at(tester, words).$1.text, const TextStyle());
    return found!;
  }

  testWidgets('headings, small text, lists and a box of code, each as it is there', (tester) async {
    await show(tester, Column(crossAxisAlignment: CrossAxisAlignment.start, children: [drawn(post('Night watch')), drawn(post('script?'))]));
    final text = tester.renderObjectList<RenderParagraph>(find.byType(RichText)).map((p) => p.text.toPlainText(includeSemanticsLabels: false)).join('\n');
    for (final marker in ['#', '**', '__', '~~', '||', '```', '-# ', '](']) {
      expect(text.replaceAll('// **not** bold', ''), isNot(contains(marker)), reason: 'no marker left');
    }
    expect(text, contains('// **not** bold'), reason: 'code is as it was typed');
    double size(String w) => styleOf(tester, w).fontSize!;
    expect(size('Night watch'), greaterThan(size('What to bring')));
    expect(size('What to bring'), greaterThan(size('In order')));
    expect(size('In order'), greaterThan(size('We saw')));
    expect(size('the gate closes'), lessThan(size('We saw')));
    expect(styleOf(tester, 'very').decoration, TextDecoration.underline);
    expect(styleOf(tester, 'cat').decoration, TextDecoration.lineThrough);

    double left(String w) => at(tester, w).$2.left;
    expect(left('a blanket'), greaterThan(left('We saw')));
    expect(left('tea, '), greaterThan(left('a blanket')));
    expect(left('the good flask'), greaterThan(left('tea, ')));
    // In a phone's typeface at the same place; a test's digits are squares.
    expect(left('lights off'), moreOrLessEquals(left('meet at the gate'), epsilon: pictures == null ? 16 : 1), reason: 'one digit or two');
    expect(left('is the count'), greaterThan(left('it is, and it fits here')), reason: 'beside its bar');
    expect(find.byKey(const ValueKey('quoted-0')), findsOneWidget);
  });

  testWidgets('a hidden line in a list shows when it’s tapped', (tester) async {
    await show(tester, drawn(post('Night watch')));
    String all() => tester.renderObjectList<RenderParagraph>(find.byType(RichText)).map((p) => p.text.toPlainText(includeSemanticsLabels: false)).join('\n');
    final before = styleOf(tester, 'a present');
    await tester.tapAt(at(tester, 'a present').$2.center);
    await tester.pump();
    expect(styleOf(tester, 'a present').color, isNot(before.color));
    expect(all(), contains('a present for Grace'));
  });

  testWidgets('a link under other words says where it goes before it opens', (tester) async {
    final copied = <String>[];
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'Clipboard.setData') copied.add((call.arguments as Map)['text'] as String);
      return null;
    });
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(const MethodChannel('signal_guilds/files'), (call) async => null);
    addTearDown(() => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, null));
    await show(tester, drawn(post('careful')));
    await tester.tapAt(at(tester, 'this one').$2.center);
    await tester.pumpAndSettle();
    expect(find.text('https://example.org/a'), findsOneWidget, reason: 'the whole address');
    expect(find.byKey(const ValueKey('link-open')), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('link-copy')));
    await tester.pumpAndSettle();
    expect(copied, ['https://example.org/a']);
    // One that says another address has its own beside it.
    expect(at(tester, 'signal.org/download').$1.text.toPlainText(), contains('evil.example'));
  });

  testWidgets('a list that reads from the right has its markers there', (tester) async {
    await show(tester, drawn(post('רשימה')));
    final list = at(tester, 'שמיכות').$2;
    final bullet = at(tester, '•').$2;
    expect(bullet.left, greaterThan(list.right - 1));
    expect(at(tester, 'and one line in English').$2.left, lessThan(20));
  });

  testWidgets('a quote has its bar where its words start', (tester) async {
    await show(tester, drawn(post('רשימה')));
    // (The bar is 4 wide and 10 from them.)
    final quote = tester.getRect(find.byKey(const ValueKey('quoted-3')));
    expect(at(tester, 'הינשוף').$2.right, moreOrLessEquals(quote.right - 14, epsilon: 1));
    final border = (tester.widget<Container>(find.byKey(const ValueKey('quoted-3'))).decoration! as BoxDecoration).border! as Border;
    expect((border.left.width, border.right.width), (0, 4));
  });

  testWidgets('the largest text fits the narrowest phone', (tester) async {
    await show(tester, Column(children: [for (final m in posts) drawn(m)]), text: 3.1, width: 320);
    expect(tester.takeException(), isNull);
  });

  testWidgets('pictures', (tester) async {
    Future<void> shoot(String name) async {
      // Until the theme has changed.
      await tester.pump(const Duration(seconds: 1));
      await tester.runAsync(() async {
        final image = await (film.currentContext!.findRenderObject()! as RenderRepaintBoundary).toImage(pixelRatio: 2);
        final png = await image.toByteData(format: ui.ImageByteFormat.png);
        File('$pictures/$name.png').writeAsBytesSync(png!.buffer.asUint8List());
      });
    }

    Widget chat() => Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [for (final m in posts) MessageTile(store: store, msg: m, grouped: false)],
        );
    addTearDown(() => Palette.wear(ashPalette));
    for (final (name, palette) in [('dark', ashPalette), ('light', lightPalette)]) {
      Palette.wear(palette);
      await show(tester, chat());
      await shoot(name);
    }
    Palette.wear(ashPalette);
    await show(tester, chat(), text: 2, width: 360);
    await shoot('large');
    await show(tester, drawn(post('careful')));
    await tester.tapAt(at(tester, 'this one').$2.center);
    await tester.pumpAndSettle();
    await shoot('link');
  }, skip: pictures == null);
}
