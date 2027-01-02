// What stands close together on the friend map: the round buttons and the
// markers at the edge, and the words under the faces in the friends' row.
import 'dart:io';
import 'dart:math';

// ignore: deprecated_member_use
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/friend_map.dart';
import 'package:signal_guilds/map_host.dart' show MapButton;

import 'map_screen_test.dart' show MapSrc, done, friend;

void main() {
  // The real font, before there's any screen: each one is told of a new
  // font, a moment later.
  setUpAll(() async {
    TestWidgetsFlutterBinding.ensureInitialized();
    final fonts = '${Platform.environment['FLUTTER_ROOT']}/bin/cache/artifacts/material_fonts';
    await (FontLoader('Roboto')..addFont(Future.value(ByteData.sublistView(File('$fonts/Roboto-Regular.ttf').readAsBytesSync())))).load();
    await pumpEventQueue();
  });

  for (final (reader, tall) in [(false, 2200.0), (true, 2200.0), (true, 1500.0)]) {
    testWidgets('no marker is under a button (screen reader: $reader, height $tall)', semanticsEnabled: reader, (tester) async {
      tester.view.physicalSize = Size(1080, tall);
      tester.view.devicePixelRatio = 2.5;
      tester.view.padding = const FakeViewPadding(top: 80, bottom: 60);
      addTearDown(tester.view.reset);
      var seen = 0;
      for (var i = 0; i < 12; i++) {
        final a = i * pi / 6;
        await tester.pumpWidget(MaterialApp(home: FriendMapScreen(source: MapSrc([friend('bea', 'Bea', 37.80 + 0.3 * cos(a), -122.45 + 0.3 * sin(a))]))));
        await tester.pumpAndSettle();
        final round = find.byType(MapButton).evaluate().map((e) => tester.getRect(find.byWidget(e.widget))).toList();
        // Back, layers and locate, and whoever can't pinch gets zoom too.
        expect(round.length, reader ? 5 : 3);
        final bea = tester.getRect(find.byKey(const ValueKey('map-edge-bea')));
        for (final b in round) {
          expect(b.overlaps(bea), isFalse, reason: '$i: $bea under $b');
        }
        seen++;
        await done(tester);
      }
      expect(seen, 12);
    });
  }

  testWidgets('the short words under a face are whole, and what is cut says so', (tester) async {
    tester.view.physicalSize = const Size(3000, 2200);
    tester.view.devicePixelRatio = 2.5;
    addTearDown(tester.view.reset);
    Map<String, dynamic> says(String key, String line) => {...friend(key, key, 37.80, -122.45), 'status': {'icon': 'none', 'line': line, 'short': line}};
    await tester.pumpWidget(MaterialApp(
        home: FriendMapScreen(source: MapSrc([says('ada', 'Around here'), says('bea', 'Out of reach'), says('cal', 'On the way'), says('dan', 'At your work with you')]))));
    await tester.pumpAndSettle();
    for (final (key, words) in [('ada', 'Around here'), ('bea', 'Out of reach'), ('cal', 'On the way'), ('dan', 'At your…')]) {
      final text = find.descendant(of: find.byKey(ValueKey('map-strip-$key')), matching: find.text(words));
      expect(text, findsOneWidget, reason: words);
      // Drawn whole: as wide on one line as the words are.
      expect(tester.renderObject<RenderBox>(text).getMaxIntrinsicWidth(double.infinity), lessThanOrEqualTo(tester.getSize(find.byKey(ValueKey('map-strip-$key'))).width));
    }
    // No spaces to cut at (Japanese, Chinese, Thai; one long word): letters,
    // not nothing, and never half of one.
    await done(tester);
    // (The font here has no Japanese: its stand-in is narrow, so there's much.)
    final long = {'eki': '東京駅のすぐ近くにいます' * 4, 'hav': 'Hafnarfjarðarkirkjugarður', 'face': '👩🏽‍🚀' * 12};
    await tester.pumpWidget(MaterialApp(home: FriendMapScreen(source: MapSrc([for (final e in long.entries) says(e.key, e.value)]))));
    await tester.pumpAndSettle();
    for (final MapEntry(:key, :value) in long.entries) {
      final column = find.byKey(ValueKey('map-strip-$key'));
      final text = tester.widgetList<Text>(find.descendant(of: column, matching: find.byType(Text))).firstWhere((t) => t.data!.endsWith('…'));
      final cut = text.data!.characters.skipLast(1);
      expect(cut, isNotEmpty);
      expect(value.characters.take(cut.length), cut, reason: 'the start of $value');
      expect(tester.renderObject<RenderBox>(find.byWidget(text)).getMaxIntrinsicWidth(double.infinity), lessThan(tester.getSize(column).width - 3), reason: text.data);
    }
    // At any width, what's said keeps off the words beside it.
    await done(tester);
    await tester.pumpWidget(MaterialApp(home: FriendMapScreen(source: MapSrc([for (var k = 0; k < 12; k++) says('f$k', 'Out of ${'i' * (8 + k)}')]))));
    await tester.pumpAndSettle();
    var whole = 0;
    for (var k = 0; k < 12; k++) {
      final column = find.byKey(ValueKey('map-strip-f$k'));
      final text = tester.widgetList<Text>(find.descendant(of: column, matching: find.byType(Text))).firstWhere((t) => t.data!.startsWith('Out of'));
      if (!text.data!.endsWith('…')) whole++;
      expect(tester.renderObject<RenderBox>(find.byWidget(text)).getMaxIntrinsicWidth(double.infinity), lessThan(tester.getSize(column).width - 3), reason: text.data);
    }
    expect(whole, inExclusiveRange(0, 12), reason: 'some fit and some are cut');
    await done(tester);
  });
}
