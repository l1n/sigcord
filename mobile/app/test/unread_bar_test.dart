// The bar over a chat's messages ("2 new messages since 4:45 PM", Mark As
// Read) keeps all its words, on a narrow phone, with the text made bigger
// and in a longer language: since when is at their end, and an ellipsis
// took it. Drawn in Roboto, as the test font is twice as wide.
import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter/services.dart' show ByteData, FontLoader;
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/jump.dart' show UnreadBar;

const _short = '2 new messages since 4:45 PM';
const _long = '50+ new messages since yesterday at 10:15 PM';
const _made = '[2 ñéééŵ ɱééššååĝééš šîîñçéé [Ðéééçééɱƀéŕ 13, 2025 ååţ 10:15 ÞṀ~]]';

void main() {
  setUpAll(() async {
    final roboto = FontLoader('Roboto');
    for (final weight in ['Regular', 'Medium', 'Bold']) {
      final bytes = File('${Platform.environment['FLUTTER_ROOT']}/bin/cache/artifacts/material_fonts/Roboto-$weight.ttf').readAsBytesSync();
      roboto.addFont(Future.value(ByteData.sublistView(bytes)));
    }
    await roboto.load();
  });

  final button = find.byKey(const ValueKey('unread-mark-read'));
  var read = 0, opened = 0;

  Future<Rect> show(WidgetTester tester, String text, double width, double scale, {TextDirection way = TextDirection.ltr}) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = Size(width, 800);
    addTearDown(tester.view.reset);
    await tester.pumpWidget(MaterialApp(
      theme: ThemeData(platform: TargetPlatform.android),
      home: Builder(
        builder: (context) => MediaQuery(
          data: MediaQuery.of(context).copyWith(textScaler: TextScaler.linear(scale)),
          child: Directionality(
            textDirection: way,
            child: Material(
                child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [UnreadBar(text: text, onTap: () => opened++, onMarkRead: () => read++)])),
          ),
        ),
      ),
    ));
    return tester.getRect(find.byKey(const ValueKey('unread-bar')));
  }

  for (final width in [320.0, 360.0, 412.0]) {
    for (final scale in [1.0, 1.3, 2.0, 3.0]) {
      testWidgets('all its words, $width wide, the text $scale times', (tester) async {
        for (final text in [_short, _long, _made]) {
          for (final way in TextDirection.values) {
            final bar = await show(tester, text, width, scale, way: way);
            final words = tester.renderObject<RenderParagraph>(find.text(text));
            expect(words.didExceedMaxLines, isFalse);
            expect(words.maxLines, isNull, reason: 'as many lines as it takes');
            final said = tester.getRect(find.text(text)), on = tester.getRect(button);
            expect(bar.expandToInclude(said), bar, reason: '$text: inside the bar');
            expect(bar.expandToInclude(on), bar, reason: '$text: the button too');
            expect(said.overlaps(on), isFalse);
            read = opened = 0;
            await tester.tap(button);
            await tester.tapAt(said.center);
            expect((read, opened), (1, 1));
          }
        }
        expect(tester.takeException(), isNull);
      });
    }
  }

  testWidgets('no higher than it was, where two lines do', (tester) async {
    final one = await show(tester, _short, 412, 1);
    expect(one.height, tester.getRect(button).height);
    expect(tester.getRect(find.text(_short)).height, lessThan(20), reason: 'one line');
    for (final text in [_short, _long]) {
      expect((await show(tester, text, 360, 1)).height, one.height, reason: text);
    }
  });
}
