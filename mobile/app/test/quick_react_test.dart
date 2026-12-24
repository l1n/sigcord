// Discord's double-tap to react (quick_react.dart), on a real message tile:
// two quick taps put the quick reaction on (or take ours back), and nothing
// inside the message waits for a second tap: a link, a spoiler and the
// quote work on one tap at once, and long-press still opens the actions.
// The native library isn't loaded under `flutter test`, so the store is a
// fake with just what a message tile reads.
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/emoji.dart' show EmojiGlyph;
import 'package:signal_guilds/emoji_use.dart';
import 'package:signal_guilds/messages.dart' show MessageTile;
import 'package:signal_guilds/quick_react.dart';
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/swipe_reply.dart';
import 'package:signal_guilds/theme.dart';

class _Store extends Fake implements GuildStore {
  final reacted = <String>[];

  @override
  Json? channel = {'group': 'g', 'kind': 'dm', 'can_react': true, 'can_send': false};
  @override
  int? actionsFor;
  @override
  List<Json> emoji = [];
  @override
  bool get isHome => true;
  @override
  DateTime? get timedOutUntil => null;
  @override
  List<Json> get memberList => const [];
  @override
  List<Json> attachmentsOf(Json msg) => const [];
  @override
  List<Json>? segmentsOf(String text) => null;
  @override
  Future<Uint8List?> avatarOf(String aci) async => null;
  @override
  bool can(String p) => false;
  @override
  Future<void> react(Json msg, Json emoji, bool add, {bool burst = false}) async => reacted.add('${add ? '+' : '-'}${emoji['v']}');
}

const _link = 'https://example.org/page';

/// Someone's message; [react]: what core's `actions` say of reacting here.
Json _msg(List<Json> spans, {List<Json> reactions = const [], Json? quote, bool react = true}) => {
      'group': 'g',
      'author': 'ada',
      'author_name': 'Ada',
      'author_color': null,
      'sent_at': DateTime(2026, 12, 15, 10).millisecondsSinceEpoch,
      'spans': spans,
      'reactions': reactions,
      'actions': {'can_react': react, 'can_reply': true, 'can_pin': true, 'can_report': true},
      if (quote != null) 'quote': quote,
    };

/// A span; [link]: core found a link there.
Json _text(String t, {bool spoiler = false, String? link}) => {
      'segment': {'t': 'text', 'text': t},
      if (spoiler) 'style': {'spoiler': true},
      if (link != null) 'link': link,
    };

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  late _Store store;
  late List<String> opened;
  late List<Json> quotes;
  final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  const files = MethodChannel('signal_guilds/files');

  setUp(() {
    store = _Store();
    // An account whose own quick reactions (Signal's) start with 👍.
    setQuickReactionsFor(store, ['👍', '❤️', '👎', '😂', '😮', '😢']);
    opened = [];
    quotes = [];
    messenger.setMockMethodCallHandler(files, (call) async {
      if (call.method == 'openUrl') opened.add((call.arguments as Map)['url'] as String);
      return true;
    });
  });
  tearDown(() => messenger.setMockMethodCallHandler(files, null));

  Future<void> show(WidgetTester tester, Json msg, {bool compact = false}) => tester.pumpWidget(MaterialApp(
        theme: buildTheme(),
        home: Scaffold(
          body: ListView(children: [
            MessageTile(store: store, msg: msg, grouped: false, compact: compact, onQuote: quotes.add),
          ]),
        ),
      ));

  Future<void> doubleTap(WidgetTester tester, Finder f) async {
    await tester.tap(f);
    await tester.pump(const Duration(milliseconds: 80));
    await tester.tap(f);
    await tester.pump();
  }

  /// The message text showing [text] (a hidden spoiler's reads as "Spoiler,
  /// tap to reveal" to screen readers, so not by its label).
  Finder textOf(String text) =>
      find.byWidgetPredicate((w) => w is RichText && w.text.toPlainText(includeSemanticsLabels: false).contains(text));

  /// The span of [text] in the tile's message text.
  TextSpan? spanOf(WidgetTester tester, String text) {
    TextSpan? found;
    for (final r in tester.widgetList<RichText>(find.byType(RichText))) {
      r.text.visitChildren((s) {
        if (s is TextSpan && s.text == text) found = s;
        return found == null;
      });
    }
    return found;
  }

  testWidgets('a double tap puts the quick reaction on, and a second takes ours back', (tester) async {
    expect(quickReactionsOf(store).emoji.first, '👍', reason: 'the actions sheet’s first');
    await show(tester, _msg([_text('hello there')]));
    await doubleTap(tester, find.textContaining('hello there', findRichText: true));
    expect(store.reacted, ['+👍']);

    // Ours is on: the same double tap takes it back, as tapping its chip does.
    store.reacted.clear();
    await show(
        tester,
        _msg([
          _text('hello there')
        ], reactions: [
          {
            'emoji': {'t': 'unicode', 'v': '👍'},
            'label': '👍',
            'count': 1,
            'me': true,
            'users': ['me'],
            'fallback': '👍',
          }
        ]));
    await tester.pump(DoubleTapToReact.within);
    await doubleTap(tester, find.textContaining('hello there', findRichText: true));
    expect(store.reacted, ['-👍']);
    await tester.pump(DoubleTapToReact.within);
  });

  testWidgets('two taps too far apart are two single taps; nowhere to react, nothing happens', (tester) async {
    await show(tester, _msg([_text('hello there')]));
    final body = find.textContaining('hello there', findRichText: true);
    await tester.tap(body);
    await tester.pump(const Duration(milliseconds: 500));
    await tester.tap(body);
    await tester.pump(DoubleTapToReact.within);
    expect(store.reacted, isEmpty);

    // Reacting taken away here (a channel override, or a timeout: core's
    // can_react says).
    await show(tester, _msg([_text('hello there again')], react: false));
    await doubleTap(tester, find.textContaining('hello there again', findRichText: true));
    expect(store.reacted, isEmpty);
    // Nor in a list of pins.
    await show(tester, _msg([_text('pinned')]), compact: true);
    await doubleTap(tester, find.textContaining('pinned', findRichText: true));
    expect(store.reacted, isEmpty);
    await tester.pump(DoubleTapToReact.within);
  });

  testWidgets('a link opens on one tap at once, and tapping it twice is no reaction', (tester) async {
    await show(tester, _msg([_text(_link, link: _link)]));
    final link = find.textContaining(_link, findRichText: true);
    await tester.tap(link);
    // No wait for a second tap: it's open as the finger lifts.
    await tester.pump();
    expect(opened, [_link]);
    await tester.pump(const Duration(milliseconds: 80));
    await tester.tap(link);
    await tester.pump();
    expect(opened, [_link, _link]);
    expect(store.reacted, isEmpty);
    await tester.pump(DoubleTapToReact.within);
  });

  testWidgets('a spoiler opens on one tap at once; the second tap of a double one doesn’t react', (tester) async {
    await show(tester, _msg([_text('the butler did it', spoiler: true)]));
    expect(spanOf(tester, 'the butler did it')!.recognizer, isNotNull, reason: 'hidden, tap to reveal');
    await tester.tap(textOf('the butler did it'));
    await tester.pump();
    expect(spanOf(tester, 'the butler did it')!.recognizer, isNull, reason: 'revealed on the first tap');
    await tester.pump(const Duration(milliseconds: 80));
    await tester.tap(textOf('the butler did it'));
    await tester.pump();
    expect(store.reacted, isEmpty, reason: 'the first tap was the spoiler’s');
    await tester.pump(DoubleTapToReact.within);
  });

  testWidgets('the quote goes to its original on one tap, at once', (tester) async {
    final q = {'author': 'bo', 'author_name': 'Bo', 'sent_at': 1, 'text': 'the original'};
    await show(tester, _msg([_text('a reply')], quote: q));
    await tester.tap(find.byKey(const ValueKey('quote')));
    await tester.pump();
    expect(quotes, [q]);
    await tester.pump(const Duration(milliseconds: 80));
    await tester.tap(find.byKey(const ValueKey('quote')));
    await tester.pump();
    expect(quotes, [q, q]);
    expect(store.reacted, isEmpty);
    await tester.pump(DoubleTapToReact.within);
  });

  testWidgets('anything inside with its own tap (an image, a poll option, a button) keeps it, at once', (tester) async {
    var reacts = 0, presses = 0;
    await tester.pumpWidget(MaterialApp(
      home: Scaffold(
        body: DoubleTapToReact(
          onDoubleTap: () => reacts++,
          child: Column(children: [
            const SizedBox(height: 40, child: Text('text')),
            InkWell(onTap: () => presses++, child: const SizedBox(width: 200, height: 80, child: Text('an image'))),
          ]),
        ),
      ),
    ));
    await tester.tap(find.text('an image'));
    await tester.pump();
    expect(presses, 1, reason: 'no wait for a second tap');
    await tester.pump(const Duration(milliseconds: 80));
    await tester.tap(find.text('an image'));
    await tester.pump();
    expect((presses, reacts), (2, 0));
    // Around it, a double tap is the message's.
    await tester.pump(DoubleTapToReact.within);
    await doubleTap(tester, find.text('text'));
    expect((presses, reacts), (2, 1));
    await tester.pump(DoubleTapToReact.within);
  });

  testWidgets('swipe to reply still takes a leftward drag', (tester) async {
    var replies = 0;
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: Scaffold(
        body: ListView(children: [
          SwipeToReply(onReply: () => replies++, child: MessageTile(store: store, msg: _msg([_text('hello there')]), grouped: false)),
        ]),
      ),
    ));
    await tester.drag(textOf('hello there'), const Offset(-120, 0));
    await tester.pumpAndSettle();
    expect(replies, 1);
    expect(store.reacted, isEmpty);
  });

  testWidgets('long-press still opens the message’s actions', (tester) async {
    await show(tester, _msg([_text('hello there')]));
    await tester.longPress(find.textContaining('hello there', findRichText: true));
    await tester.pumpAndSettle();
    expect(find.text('Reply'), findsOneWidget);
    expect(store.reacted, isEmpty);
    // Its quick reactions start with the double tap's.
    await tester.tap(find.byType(EmojiGlyph).first);
    await tester.pumpAndSettle();
    expect(store.reacted, ['+👍']);
  });
}
