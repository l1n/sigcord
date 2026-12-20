// What the on-device tests share (the *_test.dart files beside this one).
// `./dev itest ios|android` runs them on the iOS simulator or the Android
// emulator, on the demo: the app starts as it does for people, with
// SG_AUTODEMO, and the tests tap and swipe it through the integration_test
// binding (simulators take no injected taps from outside).
//
// The demo is alive (bots post, typing dots move), so nothing here waits
// for the app to settle: it pumps until what it wants shows, or a time
// runs out. `shot` names a moment for ./dev itest, which takes the
// screenshot from the host (xcrun simctl io / adb screencap) into
// build/out/itest-<platform>-<name>.png. Under `flutter test`, the binding's
// own takeScreenshot keeps its bytes on the device.

import 'dart:io';
import 'dart:ui' as ui;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show rootBundle;
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:signal_guilds/attachments.dart' show NativeFiles, PickedFile;
import 'package:signal_guilds/home.dart' show HomeScreen;
import 'package:signal_guilds/jump.dart' show JumpList;
import 'package:signal_guilds/main.dart' as app;
import 'package:signal_guilds/store.dart';
import 'package:signal_guilds/theme.dart';

void initBinding() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  // A tap that would land on something else fails there, not as a wait later.
  WidgetController.hitTestWarningShouldBeFatal = true;
}

GuildStore? _store;

/// The demo, on its home screen. The first test in a run starts the app
/// (main(), SG_AUTODEMO); later ones get the same demo back on a fresh home
/// screen (the test binding takes the widgets down after each test).
Future<GuildStore> openDemo(WidgetTester tester) async {
  final s = _store;
  if (s != null) {
    await tester.pumpWidget(MaterialApp(debugShowCheckedModeBanner: false, theme: buildTheme(), home: HomeScreen(store: s)));
    await pumpFor(tester, const Duration(milliseconds: 500));
    return s;
  }
  // The app's debug log wraps the test's error handler; the test wants
  // its own back at the end (and errors still fail the test).
  final onError = FlutterError.onError;
  await app.main();
  FlutterError.onError = onError;
  await pumpUntil(tester, () => find.byType(HomeScreen).evaluate().isNotEmpty, 'the demo to open', timeout: const Duration(seconds: 90));
  return _store = tester.widget<HomeScreen>(find.byType(HomeScreen)).store;
}

/// Draw frames for [d] (the live binding draws only what's pumped).
Future<void> pumpFor(WidgetTester tester, Duration d) async {
  final end = DateTime.now().add(d);
  while (DateTime.now().isBefore(end)) {
    await tester.pump(const Duration(milliseconds: 50));
  }
}

/// Pump until [ok], or fail saying what didn't happen.
Future<void> pumpUntil(WidgetTester tester, bool Function() ok, String what, {Duration timeout = const Duration(seconds: 20)}) async {
  final end = DateTime.now().add(timeout);
  while (!ok()) {
    if (DateTime.now().isAfter(end)) {
      final name = what.replaceAll(RegExp(r'[^A-Za-z0-9]+'), '-');
      await shot(tester, 'timeout-${name.length > 40 ? name.substring(0, 40) : name}');
      throw TestFailure('timed out after ${timeout.inSeconds}s waiting for $what');
    }
    await tester.pump(const Duration(milliseconds: 100));
  }
}

Future<void> showsUp(WidgetTester tester, Finder f, {Duration timeout = const Duration(seconds: 20)}) =>
    pumpUntil(tester, () => f.evaluate().isNotEmpty, f.describeMatch(Plurality.one), timeout: timeout);

Future<void> goesAway(WidgetTester tester, Finder f, {Duration timeout = const Duration(seconds: 20)}) =>
    pumpUntil(tester, () => f.evaluate().isEmpty, 'no more ${f.describeMatch(Plurality.many)}', timeout: timeout);

/// A screenshot from the host: once page transitions have finished,
/// ./dev itest takes it when it reads this line, so hold still a moment.
Future<void> shot(WidgetTester tester, String name) async {
  await pumpFor(tester, const Duration(milliseconds: 700));
  // ignore: avoid_print (the line ./dev itest reads)
  print('SGITEST shot $name');
  await pumpFor(tester, const Duration(milliseconds: 2000));
}

String platform() => Platform.isIOS ? 'ios' : 'android';

/// The demo server's channel called [name].
Json channel(GuildStore store, String name) => store.allChannels.firstWhere((c) => c['name'] == name);

/// Open [name] and wait until [ready] (asking again: the chat's messages
/// come in as they're delivered).
Future<void> openChannel(WidgetTester tester, GuildStore store, String name, {bool Function()? ready, String what = 'the messages'}) async {
  await store.selectChannel(channel(store, name));
  if (ready == null) return pumpFor(tester, const Duration(milliseconds: 500));
  final end = DateTime.now().add(const Duration(seconds: 30));
  while (!ready()) {
    if (DateTime.now().isAfter(end)) throw TestFailure('timed out waiting for $what in #$name');
    await pumpFor(tester, const Duration(milliseconds: 400));
    await store.selectChannel(channel(store, name));
  }
  await pumpFor(tester, const Duration(milliseconds: 500));
}

/// Scroll the chat until [f] is built, then onto the screen: back through
/// older messages first (the list grows up), then forward again.
Future<void> reveal(WidgetTester tester, Finder f) async {
  final list = find.descendant(of: find.byType(JumpList), matching: find.byType(Scrollable)).first;
  for (final step in [400.0, -400.0]) {
    for (var i = 0; i < 25 && f.evaluate().isEmpty; i++) {
      await tester.drag(list, Offset(0, step), warnIfMissed: false);
      await pumpFor(tester, const Duration(milliseconds: 200));
    }
  }
  expect(f, findsWidgets);
  await tester.ensureVisible(f.first);
  await pumpFor(tester, const Duration(milliseconds: 400));
}

/// A 480 px square picture (a Twemoji on a gradient, as the demo's), as a
/// file the app can send.
Future<PickedFile> testPicture(String name, String emoji) async {
  const size = 480.0;
  final rec = ui.PictureRecorder();
  final c = Canvas(rec);
  c.drawRect(const Rect.fromLTWH(0, 0, size, size),
      Paint()..shader = ui.Gradient.linear(Offset.zero, const Offset(size, size), const [Color(0xFF0B1D51), Color(0xFF725CAD)]));
  final data = await rootBundle.load('assets/twemoji/72x72/$emoji.png');
  final codec = await ui.instantiateImageCodec(data.buffer.asUint8List(), targetWidth: 240);
  c.drawImage((await codec.getNextFrame()).image, const Offset(120, 120), Paint());
  final img = await rec.endRecording().toImage(size.toInt(), size.toInt());
  final png = (await img.toByteData(format: ui.ImageByteFormat.png))!.buffer.asUint8List();
  final f = File('${await NativeFiles.tempDir()}/$name');
  await f.writeAsBytes(png, flush: true);
  return PickedFile(path: f.path, name: name, size: png.length, mime: 'image/png');
}
