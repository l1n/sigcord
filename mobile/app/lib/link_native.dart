// Linking, the parts only the phone can do: Linking.kt and Linking.swift
// (docs/design/linking.md).

import 'package:flutter/foundation.dart' show TargetPlatform, defaultTargetPlatform;
import 'package:flutter/services.dart';

import 'background.dart';
import 'pure.dart';

class LinkNative {
  static const ch = MethodChannel('signal_guilds/linking');

  static bool get iphone => defaultTargetPlatform == TargetPlatform.iOS;

  /// Signal's app (or Molly) is on this phone.
  static Future<bool> signal() async {
    try {
      return await ch.invokeMethod<bool>('signal') ?? false;
    } on MissingPluginException {
      // Widget tests: nothing native here.
      return false;
    }
  }

  /// Opens it. False: it isn't here.
  static Future<bool> open(String url) async => await ch.invokeMethod<bool>('open', {'url': url}) ?? false;

  /// The code, as text, a picture (a file in the shared folder) or both:
  /// straight to Signal on Android, by the share sheet otherwise. Whether
  /// it went anywhere: Android's Signal may not be here, and an iPhone's
  /// sheet may be closed again. (Android doesn't say if a share was
  /// finished.) Throws what stopped it.
  static Future<bool> share({String? text, String? picture, required bool toSignal}) async =>
      await ch.invokeMethod<bool>('share', {if (text != null) 'text': text, if (picture != null) 'picture': picture, 'signal': toSignal}) ?? false;

  /// A code is out: stay awake. Android pauses us when Signal comes to the
  /// front, unless our foreground service is up; an iPhone gives us half a
  /// minute (Linking.swift). Signal drops the code of an app that's gone.
  static Future<void> hold(bool on) async {
    if (!iphone) return NativeBackground.linking(on);
    try {
      await ch.invokeMethod<void>('hold', {'on': on});
    } on MissingPluginException {
      // Widget tests.
    }
  }

  /// Why one of these didn't work, for the person.
  static String why(Object e) => switch (e) {
        PlatformException(:final message?) => message,
        MissingPluginException() => Pure.start('cant'),
        _ => '$e',
      };
}
