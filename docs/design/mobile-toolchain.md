## Mobile toolchain (`mobile/app`)

- Flutter 3.50.3 (Dart 3.14.3), up from 3.22.2. Android builds with AGP
  9.3.1, Gradle 9.5.0 and Kotlin 2.4.20, the versions Flutter 3.50 asks
  for (it refuses AGP below 9.1.1). AGP 9's new DSL and built-in Kotlin
  stay off, as in Flutter's own template, and Flutter's Gradle plugin
  applies the Kotlin plugin. compileSdk is 36 and minSdk stays 24.
  targetSdk stayed 34 at first, and is now 36, as Google Play requires
  (see Targeting Android 16, API 36).
- RingRTC's AAR asks for core library desugaring (Signal's
  `desugar_jdk_libs` 2.0.4). AGP 7 never checked; AGP 9 does, so the app
  desugars with the same version. R8 now fails on missing classes, so
  `org.jni_zero.CommonApisJni`, which libwebrtc.jar never had, is skipped
  as RingRTC's own rules skip its sibling.
- Material stays the SDK's `package:flutter/material.dart`, which Flutter
  3.47 deprecated for the `material_ui` package. That package has moved on
  since (new defaults, such as a lighter modal scrim), and `qr_flutter`
  and `flutter_test`'s finders still use the SDK's classes, so moving to it
  wants its own look at every screen; until then each import carries a
  narrow ignore. Android pages keep 3.22's zoom transition (newer Flutter
  fades them forwards); the rest was already pinned by the app's theme.
  Screenshots before and after match except for anti-aliasing (Impeller
  replaced Skia on Android).
