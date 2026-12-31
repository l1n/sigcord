// The first screen, where somebody decides to link their Signal account:
// it says sigcord isn't Signal's (guild_core::independence), offers the demo
// in the stores' builds (guild_core::flavour), and all of it can be reached
// on the smallest phone with the largest text.
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter/services.dart' show MethodChannel, PlatformException;
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/debug_log.dart' show NativeLog;
import 'package:signal_guilds/main.dart' show StartScreen;
import 'package:signal_guilds/pure.dart';

void main() {
  final independent = Pure.independence['short'] as String;

  for (final (name, size, scale) in [
    ('an ordinary phone', const Size(393, 852), 1.0),
    // iPhone SE; iOS's largest accessibility text is about three times the
    // usual.
    ('a small phone with the largest text', const Size(320, 568), 3.1),
  ]) {
    testWidgets('says it is not Signal\'s before anyone links, on $name', (tester) async {
      tester.view
        ..physicalSize = size
        ..devicePixelRatio = 1;
      tester.platformDispatcher.textScaleFactorTestValue = scale;
      addTearDown(tester.view.reset);
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      await tester.pumpWidget(const MaterialApp(home: StartScreen(release: true, flavour: 'app-store')));

      expect(independent, contains("isn't made, endorsed or supported by Signal"));
      final line = find.text(independent), link = find.text('Link your Signal account');
      expect(line, findsOneWidget);
      expect(tester.getTopLeft(line).dy, lessThan(tester.getTopLeft(link).dy), reason: 'read before the button');
      if (scale == 1) expect(tester.getRect(line).bottom, lessThan(size.height), reason: 'seen without scrolling');
      final name = tester.renderObject<RenderParagraph>(find.descendant(of: find.text('sigcord'), matching: find.byType(RichText)));
      final letters = name.getBoxesForSelection(const TextSelection(baseOffset: 0, extentOffset: 7));
      expect(letters.map((b) => b.top).toSet(), hasLength(1), reason: 'the name is one word on one line');
      // Nothing overflows (that would fail the test by itself), and the last
      // row can be scrolled to and pressed.
      for (final f in [line, link, find.text('Try the demo server'), find.text('About & licences'), find.text('Debug log')]) {
        await tester.ensureVisible(f);
        await tester.pumpAndSettle();
        expect(f.hitTestable(), findsOneWidget);
      }

      // About says it in full, down to whose trademark it is, and what's
      // under that can be scrolled to.
      await tester.ensureVisible(find.text('About & licences'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('About & licences'));
      await tester.pumpAndSettle();
      final full = find.textContaining(Pure.independence['full'] as String), source = find.text('Source code');
      expect(full, findsOneWidget);
      expect(tester.getTopLeft(full).dy, lessThan(tester.getTopLeft(source).dy));
      await tester.ensureVisible(source);
      await tester.pumpAndSettle();
      expect(source.hitTestable(), findsOneWidget);
    });
  }

  final link = find.text('Link your Signal account'), demo = find.text('Try the demo server');

  testWidgets('the stores\' builds offer the demo under linking, and ours don\'t', (tester) async {
    for (final store in ['play', 'app-store']) {
      await tester.pumpWidget(MaterialApp(home: StartScreen(release: true, flavour: store)));
      expect(tester.getTopLeft(link).dy, lessThan(tester.getTopLeft(demo).dy), reason: store);
      expect(find.textContaining('No Signal account needed'), findsOneWidget);
    }
    for (final ours in ['direct', '']) {
      await tester.pumpWidget(MaterialApp(home: StartScreen(release: true, flavour: ours)));
      expect(link, findsOneWidget);
      expect(demo, findsNothing, reason: ours);
    }
  });

  testWidgets('what stops a start is said, and in the debug log', (tester) async {
    final log = <String>[];
    NativeLog.heard = (tag, msg) => log.add('$tag: $msg');
    addTearDown(() => NativeLog.heard = null);
    const files = MethodChannel('signal_guilds/files');
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(files, (c) async => c.method == 'tempDir' ? throw PlatformException(code: 'full', message: 'No room.') : null);
    addTearDown(() => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(files, null));
    await tester.pumpWidget(const MaterialApp(home: StartScreen(release: false)));
    for (final times in [1, 2]) {
      await tester.tap(demo);
      await tester.pumpAndSettle();
      expect(find.textContaining('No room.'), findsOneWidget);
      expect(log, hasLength(times), reason: 'the button works again');
      expect(log.last, allOf(startsWith('start: '), contains('No room.')));
    }
  });

  testWidgets('a development build leads with the demo', (tester) async {
    await tester.pumpWidget(const MaterialApp(home: StartScreen(release: false)));
    expect(tester.getTopLeft(demo).dy, lessThan(tester.getTopLeft(link).dy));
  });
}
