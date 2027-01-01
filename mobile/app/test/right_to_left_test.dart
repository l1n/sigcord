// Arabic and Hebrew on the phone (docs/design/right-to-left.md): each line
// of a message starts at the edge core says, a mention or a link is a run
// of its own, and a name reads as it's written and stays at the left. Every
// sentence is made up.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/emoji.dart';
import 'package:signal_guilds/native.dart' show Guild;
import 'package:signal_guilds/rich.dart';
import 'package:signal_guilds/store.dart' show GuildStore, Json;
import 'package:signal_guilds/theme.dart';

class _Guild extends Fake implements Guild {
  @override
  Stream<Json> get changes => const Stream.empty();

  @override
  Future<dynamic> call(String method, [Map<String, dynamic> params = const {}]) async => null;
}

Json _text(String s, {String? mention}) => {
      'segment': {'t': 'text', 'text': s},
      'style': <String, dynamic>{},
      if (mention != null) 'mention': mention,
    };

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final store = GuildStore(_Guild());

  Future<void> show(WidgetTester tester, Widget w) => tester.pumpWidget(MaterialApp(
      theme: buildTheme(),
      home: Scaffold(body: Align(alignment: Alignment.topLeft, child: SizedBox(width: 400, child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [w]))))));

  /// Where [word] is drawn.
  Rect at(WidgetTester tester, String word) {
    for (final p in tester.renderObjectList<RenderParagraph>(find.byType(RichText))) {
      final from = p.text.toPlainText().indexOf(word);
      if (from < 0) continue;
      final box = p.getBoxesForSelection(TextSelection(baseOffset: from, extentOffset: from + word.length)).first;
      return box.toRect().shift(p.localToGlobal(Offset.zero));
    }
    throw TestFailure('no $word');
  }

  testWidgets('each line starts at its own edge', (tester) async {
    final spans = [_text('שלום '), _text('@Ada', mention: 'ada'), _text(', ערב\nhello עולם\n\nend')];
    await show(tester, MessageText(store: store, spans: spans, rightToLeft: const [true, false, false, false], edited: true));
    final order = [', ', 'ערב'].map((w) => at(tester, w).left).toList();
    expect(at(tester, 'שלום').right, moreOrLessEquals(400, epsilon: 1));
    expect(at(tester, '@Ada').right, lessThan(at(tester, 'שלום').left));
    expect(order.first, lessThan(at(tester, '@Ada').left), reason: 'the comma follows the name');
    expect(order.last, lessThan(order.first));
    expect(at(tester, 'hello').left, moreOrLessEquals(0, epsilon: 1));
    expect(at(tester, 'עולם').left, greaterThan(at(tester, 'hello').right));
    expect(at(tester, 'hello').top, greaterThanOrEqualTo(at(tester, 'שלום').bottom - 1));
    final line = at(tester, 'hello').height;
    expect(at(tester, 'end').top - at(tester, 'hello').top, greaterThan(line * 1.5), reason: 'the empty line between');
    expect(at(tester, '(edited)').left, greaterThan(at(tester, 'end').left));
  });

  testWidgets('a text without any is the one it was', (tester) async {
    await show(tester, MessageText(store: store, spans: [_text('hi '), _text('@Ada', mention: 'ada'), _text('\nbye')], edited: true));
    final p = tester.renderObject<RenderParagraph>(find.byType(RichText));
    expect(p.text.toPlainText(), 'hi @Ada\nbye (edited)');
    expect(p.textDirection, TextDirection.ltr);
  });

  testWidgets('cut off after some lines, it is one text', (tester) async {
    await show(tester, MessageText(store: store, spans: [_text('שלום\nhello\nעולם')], rightToLeft: const [true, false, true], maxLines: 2));
    expect(tester.renderObject<RenderParagraph>(find.byType(RichText)).didExceedMaxLines, isTrue);
    expect(at(tester, 'שלום').right, moreOrLessEquals(400, epsilon: 1));
  });

  testWidgets('a name reads as it is written, where names are', (tester) async {
    for (final most in [1, null]) {
      await show(tester, SizedBox(width: 400, child: EmojiText('נועה (ינשוף)', store: store, maxLines: most)));
      expect(at(tester, '(ינשוף)').left, moreOrLessEquals(0, epsilon: 1));
      expect(at(tester, 'נועה').left, greaterThan(at(tester, 'ינשוף').right));
    }
    // No wider than it is, as it was.
    await show(tester, Row(mainAxisSize: MainAxisSize.min, children: [EmojiText('נועה', store: store), const Text('|')]));
    expect(at(tester, '|').left, moreOrLessEquals(at(tester, 'נועה').right, epsilon: 1));
  });

  testWidgets('what takes more rows starts at the right', (tester) async {
    await show(tester, SizedBox(width: 400, child: EmojiText('ראשון ${'מילים ' * 30}אחרון', store: store)));
    expect(at(tester, 'ראשון').right, moreOrLessEquals(400, epsilon: 1));
    expect(at(tester, 'אחרון').top, greaterThan(at(tester, 'ראשון').bottom - 1));
  });

  testWidgets('a name turns no phrase of ours round', (tester) async {
    await show(tester, SizedBox(width: 400, child: EmojiText('נועה is typing…', store: store, maxLines: 1, ours: true)));
    expect(at(tester, 'נועה').left, moreOrLessEquals(0, epsilon: 1));
    expect(at(tester, 'typing').left, greaterThan(at(tester, 'נועה').right));
  });

  test('core is asked only of what may be', () {
    expect(directionOf('Ada'), isNull);
    expect(directionOf('🦉 naïve — “世界”'), isNull);
    expect(directionOf('Ada נועה'), TextDirection.ltr);
    expect(directionOf('🦉 مرحبا'), TextDirection.rtl);
  });
}
