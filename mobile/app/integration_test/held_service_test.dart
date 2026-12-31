// On an Android device, on the demo (./dev itest android; see itest.dart):
// the foreground services that keep us up (HeldService.kt): a call's, Stay
// connected's (and a link code's) and location sharing's. Each is started
// and stopped faster than Android brings it up. Android ends the app when a
// service goes before a start of it reached startForeground, so a service
// that forgets one takes this test down with it.
//
// There's no call, no link and no location behind them, and nothing opens
// the microphone.

import 'dart:io' show Platform;

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'itest.dart';

const _debug = MethodChannel('signal_guilds/debug');

// ServiceInfo's FOREGROUND_SERVICE_TYPE_…
const _location = 0x8, _screen = 0x20, _microphone = 0x80, _messaging = 0x200, _short = 0x800;

/// Each service, and what it's for once it's up.
const _services = {'call': _microphone, 'connected': _messaging, 'location': _location};

Future<void> _do(String of, List<String> steps) => _debug.invokeMethod('held', {'of': of, 'steps': steps});

/// types: what it's up for now (null: it's gone); heard: the types of every
/// startForeground since the last [_do], and refused: of those Android didn't
/// take; told: what each start was answered.
Future<Map<Object?, Object?>> _state(String of) async =>
    (await _debug.invokeMethod<Map<Object?, Object?>>('heldState', {'of': of}))!;

/// Waits until [of] is up for [types] (null: gone) after as many
/// startForegrounds as [heard] names, then sees that it stays so.
Future<void> _comes(WidgetTester tester, String of,
    {required int? types, required List<int> heard, List<int> refused = const [], required List<bool> told}) async {
  final want = {'types': types, 'heard': heard, 'refused': refused, 'told': told};
  Map<String, Object?> now = {};
  Future<void> look() async {
    final s = await _state(of);
    now = {for (final k in want.keys) k: s[k]};
  }

  final end = DateTime.now().add(const Duration(seconds: 20));
  do {
    await pumpFor(tester, const Duration(milliseconds: 50));
    await look();
  } while (!equals(want).matches(now, {}) && DateTime.now().isBefore(end));
  await pumpFor(tester, const Duration(milliseconds: 700));
  await look();
  expect(now, want, reason: of);
}

Future<void> _allowed(WidgetTester tester, String what, String key) async {
  // ignore: avoid_print (./dev itest allows it: scripts/itest.sh)
  print('SGITEST $what');
  final end = DateTime.now().add(const Duration(seconds: 60));
  while ((await _state('call'))[key] != true) {
    if (DateTime.now().isAfter(end)) throw TestFailure('$key was never allowed');
    await pumpFor(tester, const Duration(milliseconds: 200));
  }
}

void main() {
  initBinding();
  if (!Platform.isAndroid) return testWidgets('services are Android’s', (tester) async {}, skip: true);

  testWidgets('one that Android won’t have goes, and we stay', (tester) async {
    await openDemo(tester);
    // Location without its permission (a fresh install), a screen share
    // nobody said yes to, and a call without the microphone's.
    expect((await _state('location'))['located'], isFalse);
    await _do('location', ['start']);
    await _comes(tester, 'location', types: null, heard: [_location], refused: [_location], told: [true]);
    await _do('call', ['start']);
    await _comes(tester, 'call', types: null, heard: [_microphone], refused: [_microphone], told: [false]);
    await _do('call', ['share the screen']);
    await _comes(tester, 'call', types: null, heard: [_microphone | _screen], refused: [_microphone | _screen], told: [false]);
  });

  for (final MapEntry(key: of, value: types) in _services.entries) {
    // The call's ready says whether it's up for that start; the other two
    // only that Android took it.
    final off = of != 'call';

    testWidgets('$of: stopped as it starts, and started again', (tester) async {
      await openDemo(tester);
      if (of == 'call') await _allowed(tester, 'mic', 'microphone');
      if (of == 'location') await _allowed(tester, 'location', 'located');

      // Up, and gone again.
      await _do(of, ['start']);
      await _comes(tester, of, types: types, heard: [types], told: [true]);
      await _do(of, ['stop']);
      await _comes(tester, of, types: null, heard: [], told: []);

      // Called off before it came up: it holds nothing, and goes.
      await _do(of, ['start', 'stop']);
      await _comes(tester, of, types: null, heard: [_short], told: [off]);

      // The start after a stop wins.
      await _do(of, ['start', 'stop', 'start']);
      await _comes(tester, of, types: types, heard: [_short, types], told: [off, true]);
      // And over one that's up.
      await _do(of, ['stop', 'start']);
      await _comes(tester, of, types: types, heard: [types], told: [true]);

      // Up, then started again (a call's camera, a sync) and off at once:
      // the one that's up gives way too, however many starts came. (Android
      // takes a shortService in place of what it was.)
      for (final again in [1, 2]) {
        await _do(of, [...List.filled(again, 'start'), 'stop']);
        await _comes(tester, of, types: null, heard: List.filled(again, _short), told: List.filled(again, off));
        await _do(of, ['start']);
        await _comes(tester, of, types: types, heard: [types], told: [true]);
      }
      await _do(of, ['stop']);
      await _comes(tester, of, types: null, heard: [], told: []);

      // 20 at once, then 20 stopped a little later each time.
      await _do(of, [for (var i = 0; i < 20; i++) ...['start', 'stop']]);
      await _comes(tester, of, types: null, heard: List.filled(20, _short), told: List.filled(20, off));
      for (var i = 0; i < 20; i++) {
        await _do(of, ['start']);
        await pumpFor(tester, Duration(milliseconds: 5 * i));
        await _do(of, ['stop']);
      }
      await pumpFor(tester, const Duration(seconds: 1));
      await _do(of, ['start']);
      await _comes(tester, of, types: types, heard: [types], told: [true]);
      await _do(of, ['stop']);
      await _comes(tester, of, types: null, heard: [], told: []);
    });
  }

  testWidgets('Hang up on the call’s notification doesn’t keep its service up', (tester) async {
    await openDemo(tester);
    await _do('call', ['start']);
    await _comes(tester, 'call', types: _microphone, heard: [_microphone], told: [true]);
    await _do('call', ['press']);
    await pumpFor(tester, const Duration(seconds: 1));
    await _do('call', ['stop']);
    await _comes(tester, 'call', types: null, heard: [], told: []);
    // One that comes late, with nothing up, stays no longer.
    await _do('call', ['press']);
    await _comes(tester, 'call', types: null, heard: [], told: []);
  });
}
