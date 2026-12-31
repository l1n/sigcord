// The first screen, where somebody decides to link their Signal account:
// it says sigcord isn't Signal's (guild_core::independence), offers the demo
// in the stores' builds (guild_core::flavour), and all of it can be reached
// on the smallest phone with the largest text. The steps after it:
// entry_view_test.dart and link_flow_test.dart.
import 'dart:async';
import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show MethodChannel, PlatformException;
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/debug_log.dart' show NativeLog;
import 'package:signal_guilds/main.dart' show StartScreen;
import 'package:signal_guilds/pure.dart';

void main() {
  final independent = Pure.independence['short'] as String;
  final start = find.text('Start with Signal'), demo = find.text('Just look around, no account needed');

  // Never pumpAndSettle here: what opens it isn't waited for, and the steps
  // after it have a picture that never settles.
  Future<void> settle(WidgetTester tester) async {
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
  }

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
      final line = find.text(independent);
      expect(line, findsOneWidget);
      if (scale == 1) {
        for (final f in [start, demo, line]) {
          expect(tester.getRect(f).bottom, lessThan(size.height), reason: 'seen without scrolling');
        }
      }
      // Nothing overflows (that would fail the test by itself), and the last
      // row can be scrolled to and pressed.
      for (final f in [start, demo, line]) {
        await tester.ensureVisible(f);
        await settle(tester);
        expect(f.hitTestable(), findsOneWidget);
      }

      // Out of the way, but here: About and the debug log. About says it in
      // full, down to whose trademark it is, and what's under that can be
      // scrolled to.
      await tester.tap(find.byIcon(Icons.more_horiz_rounded));
      await settle(tester);
      expect(find.text('Debug log').hitTestable(), findsOneWidget);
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

  testWidgets('one big button, and the demo under it where it\'s offered', (tester) async {
    for (final (release, flavour, offered) in [
      (true, 'play', true),
      (true, 'app-store', true),
      (true, 'direct', false),
      (true, '', false),
      // A development build, whoever's.
      (false, '', true),
    ]) {
      await tester.pumpWidget(MaterialApp(home: StartScreen(key: UniqueKey(), release: release, flavour: flavour)));
      expect(find.byType(FilledButton), findsOneWidget);
      expect(demo, offered ? findsOneWidget : findsNothing, reason: '$flavour, release: $release');
      if (offered) expect(tester.getTopLeft(start).dy, lessThan(tester.getTopLeft(demo).dy), reason: flavour);
    }
  });

  testWidgets('an account whose files are here is never shown the way in, not for a frame', (tester) async {
    // Its opening stops here: a real one would ask this computer's key store.
    const files = MethodChannel('signal_guilds/files');
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(files, (c) => Completer<Object?>().future);
    addTearDown(() => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(files, null));
    for (final (what, name, here) in [
      ('plain or encrypted', 'presage.db', true),
      // A move to encrypted files, ended between its two renames
      // (docs/design/encryption-at-rest.md).
      ('half way through a move', 'presage.db.sigcord-checked', true),
      ('a move that hadn\'t checked its copy, and no account', 'presage.db.sigcord-sealing', false),
      ('nothing', 'other', false),
    ]) {
      final dir = Directory.systemTemp.createTempSync('sg-first');
      addTearDown(() => dir.deleteSync(recursive: true));
      File('${dir.path}/$name').writeAsStringSync('made up');
      await tester.pumpWidget(MaterialApp(home: StartScreen(key: UniqueKey(), files: dir.path)));
      expect(start, here ? findsNothing : findsOneWidget, reason: what);
      await settle(tester);
      expect(start, here ? findsNothing : findsOneWidget, reason: '$what, later');
    }
  });

  testWidgets('its own colours, light or dark as the phone is, whatever the theme', (tester) async {
    addTearDown(tester.platformDispatcher.clearPlatformBrightnessTestValue);
    Color behind() => tester.widget<Scaffold>(find.byType(Scaffold).last).backgroundColor!;
    await tester.pumpWidget(MaterialApp(theme: ThemeData.dark(), home: const StartScreen()));
    final light = behind();
    expect(ThemeData.estimateBrightnessForColor(light), Brightness.light);
    tester.platformDispatcher.platformBrightnessTestValue = Brightness.dark;
    await tester.pump();
    expect(ThemeData.estimateBrightnessForColor(behind()), Brightness.dark);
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
      await settle(tester);
      expect(find.textContaining('No room.'), findsOneWidget);
      expect(log, hasLength(times), reason: 'the button works again');
      expect(log.last, allOf(startsWith('start: '), contains('No room.')));
    }
  });
}
