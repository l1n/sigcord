// What the friend map's playful half feels like in the hand (Feel.kt,
// Feel.swift; "signal_guilds/feel"): a tap of some strength for each thing
// that lands, a hum for a buzz that's held. What a friend sends isn't felt
// while the phone is on Do Not Disturb or silent; what the person does
// here follows the phone's own setting for touch feedback.

import 'dart:async';

import 'package:flutter/services.dart';

class Feel {
  Feel._();
  static const ch = MethodChannel('signal_guilds/feel');

  static Future<void> _call(String method, Map<String, Object?> args) async {
    try {
      await ch.invokeMethod<void>(method, args);
    } on MissingPluginException {
      // Tests, and a build with no such side.
    } on PlatformException {
      // A phone with no motor: nothing to feel.
    }
  }

  /// One landing, 0 to 1. [from]: a friend sent it.
  static void tap(double strength, {bool from = false}) => unawaited(_call('tap', {'strength': strength.clamp(0.05, 1.0), 'from': from}));

  /// A hum until [still], or for [most] at the longest, should nobody say.
  static void hum({required Duration most, bool from = false}) => unawaited(_call('hum', {'ms': most.inMilliseconds, 'from': from}));
  static void still() => unawaited(_call('still', const {}));

  /// Two phones have met: a rise, then a thump.
  static void meet() => unawaited(_call('meet', const {}));
}
