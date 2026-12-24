// On the device, on the demo (./dev itest; see itest.dart): RingRTC as we
// build it, calling itself. Two of our call engines in the app's process
// call each other with no network and no Signal, through the same glue real
// calls take (Loopback.kt and GroupLoopback.kt on Android, Loopback.swift
// and GroupLoopback.swift on iPhone, which say what each step checks).
// Sound is made up and so is video: no microphone's sound, no camera. On
// iPhone no microphone or speaker is opened at all; on Android they are
// (hence the permission), but WebRTC gets the made-up sound.

import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/calls.dart' show NativeCalls;

import 'itest.dart';

Future<Map<String, dynamic>> loopback(WidgetTester tester, {bool group = false}) async {
  // Pumped meanwhile: the app is alive, as in a call.
  Map<String, dynamic>? r;
  Object? failed;
  NativeCalls.loopback(group: group).then<void>((v) => r = v).catchError((Object e) {
    failed = e;
  });
  await pumpUntil(tester, () => r != null || failed != null, 'the loopback call', timeout: const Duration(minutes: 2));
  if (failed != null) throw TestFailure('$failed');
  // ignore: avoid_print (kept in the log: each step and when)
  print('loopback: ${jsonEncode(r)}');
  return r!;
}

void main() {
  initBinding();

  testWidgets('a 1:1 call: sound both ways, video, a share, Deafen, mute, the end', (tester) async {
    await openDemo(tester);
    if (Platform.isAndroid) {
      final allowed = File('${Directory.systemTemp.path}/sg-itest-mic');
      // ignore: avoid_print (./dev itest allows it: scripts/itest.sh)
      print('SGITEST mic');
      await pumpUntil(tester, allowed.existsSync, 'the microphone allowed', timeout: const Duration(seconds: 60));
    }
    final r = await loopback(tester);
    expect(r['ok'], isTrue, reason: jsonEncode(r));
    expect(r['sound'], 'checked');
    expect(r['mute_heard'], isTrue);
    expect((r['video'] as Map)['ok'], isTrue);
  });

  testWidgets('a group call, as far as it goes without Signal’s call server', (tester) async {
    await openDemo(tester);
    final r = await loopback(tester, group: true);
    expect(r['ok'], isTrue, reason: jsonEncode(r));
    expect(r['sound'], 'checked');
  });
}
