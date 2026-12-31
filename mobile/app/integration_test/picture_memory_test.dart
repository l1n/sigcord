// On the device, on the demo (./dev itest; see itest.dart): a chat of 300
// photos from a 12-megapixel camera, scrolled to its first and back, keeps
// to a set amount of memory (docs/design/picture-memory.md, On the phones).

import 'dart:io';
import 'dart:math' as math;

import 'package:flutter/scheduler.dart' show SchedulerBinding;
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:signal_guilds/attachments.dart' show NativeFiles;
import 'package:signal_guilds/jump.dart';
import 'package:signal_guilds/pure.dart';

import 'itest.dart';

const photos = int.fromEnvironment('SG_PHOTOS', defaultValue: 300);

/// Over what it takes with the photos posted and none shown, once they've
/// all been seen and the system wants its memory back: less than their files
/// alone. It was 73 at most in five runs on an emulator, and 131 at least in
/// four while every file seen was kept.
const mostMb = 130;

void main() {
  initBinding();

  testWidgets('hundreds of photos are scrolled through in little memory', (tester) async {
    final store = await openDemo(tester);
    await store.guild.callApart('demo.photos', {'dir': await NativeFiles.tempDir(), 'count': photos});
    await pumpFor(tester, const Duration(seconds: 2));
    final status = File('/proc/self/status');
    // Our own pages: the files mapped into all of an Android app come and go
    // by the hundred MB, and would hide what this looks for.
    int mb() {
      if (!status.existsSync()) return ProcessInfo.currentRss >> 20;
      final s = status.readAsStringSync();
      int kb(String name) => int.parse(RegExp('$name:\\s+(\\d+) kB').firstMatch(s)![1]!);
      return (kb('RssAnon') + kb('VmSwap')) >> 10;
    }

    final before = mb();
    await openChannel(tester, store, 'memes');
    await pumpUntil(tester, () => store.messages.any((m) => m['body'] == 'photo ${photos - 1}'), 'the newest photo');
    final list = find.descendant(of: find.byType(JumpList), matching: find.byType(Scrollable)).first;
    var most = 0;
    final took = <int>[];
    SchedulerBinding.instance.addTimingsCallback((t) => took.addAll(t.map((f) => f.totalSpan.inMicroseconds)));
    for (final (way, last) in [(1.0, 0), (-1.0, photos - 1)]) {
      final seen = find.textContaining(RegExp('^photo $last\$'), findRichText: true);
      for (var i = 0; seen.evaluate().isEmpty; i++) {
        if (i > photos * 6) fail('never came to photo $last');
        await tester.drag(list, Offset(0, way * 300), warnIfMissed: false);
        await pumpFor(tester, const Duration(milliseconds: 120));
        most = math.max(most, mb() - before);
      }
    }
    final end = mb(), decoded = PaintingBinding.instance.imageCache.currentSizeBytes >> 20;
    took.sort();
    String ms(double at) => (took[((took.length - 1) * at).round()] / 1000).toStringAsFixed(1);
    // For the log of whoever runs it.
    // ignore: avoid_print
    print('PICTURES $photos photos: $before MB before, $most more at most, ${end - before} more at the end; '
        '$decoded MB decoded; frames ${ms(.5)} ms, 95% ${ms(.95)}, 99% ${ms(.99)}');
    tester.binding.handleMemoryPressure();
    await pumpFor(tester, const Duration(seconds: 3));
    final left = mb() - before;
    // ignore: avoid_print
    print('PICTURES once memory is short: $left MB more, ${PaintingBinding.instance.imageCache.currentSizeBytes >> 20} MB decoded');
    expect(decoded, lessThanOrEqualTo(Pure.pictureBudget >> 20));
    expect(left, lessThan(mostMb));
  }, timeout: const Timeout(Duration(minutes: 20)));
}
