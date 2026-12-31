// Linking, the parts the iPhone does its own way: Linking.swift. Android's
// are NativeFiles.shareToSignal and NativeBackground.linking.

import 'package:flutter/foundation.dart' show TargetPlatform, defaultTargetPlatform;
import 'package:flutter/services.dart';

import 'attachments.dart';
import 'background.dart';

class LinkNative {
  static const ch = MethodChannel('signal_guilds/linking');

  static bool get iphone => defaultTargetPlatform == TargetPlatform.iOS;

  /// The code to Signal: its own share screen on Android, iOS's share sheet
  /// on an iPhone. Throws what stopped it; a sheet that's closed again isn't
  /// an error.
  static Future<void> share(String code) => iphone ? ch.invokeMethod('share', {'text': code}) : NativeFiles.shareToSignal(code);

  /// A code is out: stay awake, on the iPhone as long as iOS lets us.
  static Future<void> hold(bool on) async {
    if (!iphone) return NativeBackground.linking(on);
    try {
      await ch.invokeMethod('hold', {'on': on});
    } on MissingPluginException {
      // Widget tests: nothing native here.
    }
  }

  /// Why the code wasn't shared, for the person.
  static String why(Object e) => switch (e) {
        PlatformException(:final message?) => message,
        MissingPluginException() => 'This version of sigcord can’t share it.',
        _ => '$e',
      };
}
