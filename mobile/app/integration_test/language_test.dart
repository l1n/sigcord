// The app in the made-up language (docs/design/languages.md), on a phone:
// chosen in Settings, which says it all then, and back. The library has that
// language only when asked: SG_MADE_UP_WORDS=1 ./dev itest ios|android
// language_test.dart. Without, there's only English and nothing to choose.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/pure.dart';
import 'package:signal_guilds/trays.dart';

import 'itest.dart';

void main() {
  initBinding();

  Future<void> settings(WidgetTester tester) async {
    tester.state<TraysState>(find.byType(Trays)).openDrawer();
    await tapStill(tester, find.byIcon(Icons.settings_rounded));
    await showsUp(tester, find.byIcon(Icons.palette_outlined));
  }

  testWidgets('Settings in the made-up language', (tester) async {
    await openDemo(tester);
    await settings(tester);
    if ((Pure.language(null)['choices'] as List).length < 2) {
      expect(find.byKey(const ValueKey('settings-language')), findsNothing);
      return;
    }
    await shot(tester, 'language-english');
    await tapStill(tester, find.byKey(const ValueKey('settings-language')));
    await tapStill(tester, find.byKey(const ValueKey('language-en-XA')));
    await pumpUntil(tester, () => Pure.language(null)['code'] == 'en-XA', 'the made-up language');
    await shot(tester, 'language-choice');
    Navigator.of(tester.element(find.byKey(const ValueKey('language-en-XA')))).pop();

    await settings(tester);
    // Every row in the list, off the screen too: a whole phrase, in its
    // brackets, a version's number, or the language's own name.
    await pumpFor(tester, const Duration(seconds: 1));
    final sheet = find.ancestor(of: find.byIcon(Icons.palette_outlined), matching: find.byType(SingleChildScrollView)).first;
    final bare = [
      for (final t in tester.widgetList<Text>(find.descendant(of: sheet, matching: find.byType(Text), skipOffstage: false)))
        if (t.data case final s? when RegExp('[A-Za-z]{2}').hasMatch(s) && !s.startsWith('[') && s != 'Made up (en-XA)') s,
    ];
    expect(bare, isEmpty);
    await shot(tester, 'language-settings');
    await tapStill(tester, find.byIcon(Icons.palette_outlined));
    await pumpFor(tester, const Duration(seconds: 1));
    await shot(tester, 'language-appearance');
    Navigator.of(tester.element(find.text(Pure.settingsWords['about_themes'] as String))).pop();

    await settings(tester);
    await tapStill(tester, find.byKey(const ValueKey('settings-language')));
    await tapStill(tester, find.byKey(const ValueKey('language-system')));
    await pumpUntil(tester, () => Pure.language(null)['code'] == 'en', 'English');
    await showsUp(tester, find.text('Language'));
  });
}
