// How far apart letters are set (text_spacing.dart): as iOS sets its own on
// an iPhone, at every text size; Material's on Android.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/chat_style.dart' show lookTheme;
import 'package:signal_guilds/skin.dart';
import 'package:signal_guilds/text_spacing.dart';
import 'package:signal_guilds/theme.dart';

import 'core_demo.dart';

void main() {
  test('iOS’s cut and spacing by size, between sizes too, and level past the last', () {
    expect(appleLetters(12), (family: 'CupertinoSystemText', spacing: 0.0));
    expect(appleLetters(17), (family: 'CupertinoSystemText', spacing: -0.43));
    expect(appleLetters(15.5).spacing, closeTo(-0.27, 1e-9));
    expect(appleLetters(8), appleLetters(10));
    expect(appleLetters(19.4), (family: 'CupertinoSystemText', spacing: -0.45));
    expect(appleLetters(20), (family: 'CupertinoSystemDisplay', spacing: 0.49));
    expect(appleLetters(60), appleLetters(24));
  });

  /// What [text] is drawn with.
  (String?, double?) drawn(WidgetTester tester, String text) {
    final style = tester.renderObject<RenderParagraph>(find.descendant(of: find.text(text), matching: find.byType(RichText))).text.style!;
    return (style.fontFamily, style.letterSpacing);
  }

  Widget words(TextScaler text) => MediaQuery(
        data: MediaQueryData(textScaler: text),
        child: Builder(
          builder: (context) => MaterialApp(
            theme: buildTheme(null, text),
            home: Scaffold(
              appBar: AppBar(title: const Text('a bar')),
              body: Column(children: [
                const Text('plain'),
                const ListTile(title: Text('a row')),
                TextButton(onPressed: () {}, child: const Text('a button')),
                Builder(builder: (context) => Text('a message', style: textAt(context, 15.5).copyWith(height: 1.35))),
                const OnPaper(Ground.over, child: Text('on a wallpaper')),
              ]),
            ),
          ),
        ),
      );

  testWidgets('an iPhone has iOS’s, at large text too', variant: TargetPlatformVariant.only(TargetPlatform.iOS), (tester) async {
    // The chat's own theme, on a wallpaper.
    final core = CoreDemo.start(), chat = core.channel('general');
    addTearDown(core.stop);
    core.call('set_wallpaper', {'place': 'chat:$chat', 'paper': {'kind': 'preset', 'id': 'aqua'}});
    Palette.wear(defaultPalette, core.call('chat_look', {'group': chat, 'theme': lookTheme()}) as Map<String, dynamic>);
    addTearDown(() => Palette.wear(defaultPalette));
    expect(Palette.onPaper, isTrue);
    const text = 'CupertinoSystemText', display = 'CupertinoSystemDisplay';
    await tester.pumpWidget(words(TextScaler.noScaling));
    expect(drawn(tester, 'plain'), (text, -0.15));
    expect(drawn(tester, 'on a wallpaper'), (text, -0.15));
    expect(drawn(tester, 'a row'), (text, -0.31));
    expect(drawn(tester, 'a button'), (text, -0.15));
    expect(drawn(tester, 'a message'), (text, appleLetters(15.5).spacing));
    expect(drawn(tester, 'a bar'), (display, 0.38));
    await tester.pumpWidget(words(const TextScaler.linear(2)));
    await tester.pumpAndSettle();
    for (final w in ['plain', 'on a wallpaper', 'a row', 'a message', 'a bar']) {
      expect(drawn(tester, w), (display, 0.35), reason: w);
    }
  });

  testWidgets('Android has Material’s', variant: TargetPlatformVariant.only(TargetPlatform.android), (tester) async {
    for (final text in const [TextScaler.noScaling, TextScaler.linear(2)]) {
      await tester.pumpWidget(words(text));
      await tester.pumpAndSettle();
      expect(drawn(tester, 'plain'), ('Roboto', 0.25));
      expect(drawn(tester, 'a row'), ('Roboto', 0.5));
      expect(drawn(tester, 'a button'), ('Roboto', 0.1));
      expect(drawn(tester, 'a message'), ('Roboto', 0.25));
      expect(drawn(tester, 'a bar'), ('Roboto', 0.0));
    }
  });
}
