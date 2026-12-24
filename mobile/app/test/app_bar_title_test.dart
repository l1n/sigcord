// Screen titles start on the left on both phones (theme.dart's
// appBarTheme), as the desktop's headers and Discord's chat headers do.
// Flutter's default centres a title on iOS when its bar has one action or
// none, and starts it on the left on Android, so the same screen looked
// different on each.

import 'package:flutter/foundation.dart';
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/theme.dart';

/// Where each platform put the title, to compare.
final _lefts = <TargetPlatform, Map<int, double>>{};

void main() {
  const both = TargetPlatformVariant({TargetPlatform.android, TargetPlatform.iOS});

  testWidgets('a screen’s title starts on the left, with no action, one or two', (tester) async {
    tester.view.physicalSize = const Size(390 * 3, 844 * 3);
    tester.view.devicePixelRatio = 3;
    addTearDown(tester.view.reset);
    final platform = defaultTargetPlatform;
    for (final actions in [0, 1, 2]) {
      await tester.pumpWidget(MaterialApp(
        theme: buildTheme(),
        home: Scaffold(
          appBar: AppBar(
            leading: const BackButton(),
            title: const Text('Blocked'),
            actions: [for (var i = 0; i < actions; i++) IconButton(onPressed: () {}, icon: const Icon(Icons.search))],
          ),
        ),
      ));
      final title = tester.getRect(find.text('Blocked'));
      final back = tester.getRect(find.byType(BackButton));
      expect(Theme.of(tester.element(find.text('Blocked'))).platform, platform);
      expect(title.left, lessThan(back.right + 24), reason: 'next to back on $platform with $actions action(s), not centred');
      (_lefts[platform] ??= {})[actions] = title.left;
    }
    final other = _lefts[platform == TargetPlatform.iOS ? TargetPlatform.android : TargetPlatform.iOS];
    if (other != null) expect(_lefts[platform], other, reason: 'the same place on Android and iOS');
  }, variant: both);
}
