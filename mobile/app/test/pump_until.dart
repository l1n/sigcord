// Waiting in a widget test for work that takes real time: a picture the app
// writes to a file (paste.dart's savePasted) or a share's copies it deletes.
// testWidgets runs the app on a fake clock, so that work moves on only while
// tester.runAsync lets the real event loop turn, and each file operation
// the app awaits there takes a turn of its own: a paste's write is four
// (open, write, flush, close), and what it brings shows at the frame after.
// A fixed 5 × 20 ms was just enough on a quiet machine and too little on a
// busy one, where one slow flush cost a turn. So wait for what the work
// brings, for as long as it takes, and fail saying what never came.

import 'package:flutter_test/flutter_test.dart';

/// Pumps frames until [done] holds, letting real work run between them;
/// fails, saying it waited for [what], if [done] still doesn't hold after
/// [timeout] of real time.
Future<void> pumpUntil(WidgetTester tester, bool Function() done, String what, {Duration timeout = const Duration(seconds: 10)}) async {
  final waited = Stopwatch()..start();
  while (true) {
    await tester.pump();
    if (done()) return;
    if (waited.elapsed > timeout) fail('Waited ${timeout.inSeconds} s for $what, and it never came.');
    await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 5)));
  }
}
