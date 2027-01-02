// The phone app's screens as pictures, without a phone or an emulator
// (docs/design/edit-loop.md, One phone picture): the app itself on core's
// demo, on the core library built for this Mac, walked by the steps in
// states.txt and drawn straight to files.
//
// Not among the tests (test/): `./dev shot --phone NAME` runs it
// (scripts/phone_shots.py), and says in SG_SHOT what to draw, and how.

import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

import 'walk.dart';

void main() {
  final asked = jsonDecode(Platform.environment['SG_SHOT'] ?? (throw StateError('SG_SHOT is not set: this runs under ./dev shot --phone'))) as Map<String, dynamic>;
  for (final state in (asked['states'] as List).cast<Map<String, dynamic>>()) {
    // Each on a demo of its own, just started: what one does is never in the
    // next one's picture, and any of them can be drawn alone.
    testWidgets(state['name'] as String, timeout: const Timeout(Duration(minutes: 2)), (tester) => Walk(tester, asked, state).go());
  }
}
