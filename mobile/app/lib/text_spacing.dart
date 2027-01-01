// How letters are set on an iPhone. iOS picks its own font's cut by size
// and sets the letters closer or wider to go with it (tracking); Flutter
// has two cuts, Text and Display, and leaves both choices to the style.
// Material's styles have what suits Android's Roboto, which in San
// Francisco was loose: a line of a chat came out 7% wider than in iOS's own
// apps. And what's small in a bar's title had Display, meant for large
// letters, which was too close. Android keeps Material's.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

/// Text's spacing at 10, 11, … 19 points: Apple's (Human Interface
/// Guidelines, Typography, Tracking values).
const _text = [0.12, 0.06, 0.0, -0.08, -0.15, -0.23, -0.31, -0.43, -0.44, -0.45];

/// Display's at 20, 21, … 24, and from there on: what makes a line as wide
/// as iOS's, measured. Apple's own numbers go with cuts in between the two.
const _display = [0.49, 0.43, 0.38, 0.36, 0.35];

/// iOS's cut and letter spacing at [size] points, as it's drawn.
({String family, double spacing}) appleLetters(double size) {
  final display = size >= 19.5;
  final sizes = display ? _display : _text;
  final at = (size - (display ? 20 : 10)).clamp(0.0, sizes.length - 1.0), i = at.floor();
  final spacing = i + 1 < sizes.length ? sizes[i] + (sizes[i + 1] - sizes[i]) * (at - i) : sizes.last;
  return (family: display ? 'CupertinoSystemDisplay' : 'CupertinoSystemText', spacing: spacing);
}

/// [theme] with iOS's letters for each style's own size, at the phone's
/// text size ([text]).
TextTheme appleTextTheme(TextTheme theme, TextScaler text) {
  const m = Typography.englishLike2021;
  TextStyle? at(TextStyle? style, TextStyle? size) {
    final (:family, :spacing) = appleLetters(text.scale(size!.fontSize!));
    return style?.copyWith(fontFamily: family, letterSpacing: spacing);
  }

  return TextTheme(
    displayLarge: at(theme.displayLarge, m.displayLarge),
    displayMedium: at(theme.displayMedium, m.displayMedium),
    displaySmall: at(theme.displaySmall, m.displaySmall),
    headlineLarge: at(theme.headlineLarge, m.headlineLarge),
    headlineMedium: at(theme.headlineMedium, m.headlineMedium),
    headlineSmall: at(theme.headlineSmall, m.headlineSmall),
    titleLarge: at(theme.titleLarge, m.titleLarge),
    titleMedium: at(theme.titleMedium, m.titleMedium),
    titleSmall: at(theme.titleSmall, m.titleSmall),
    bodyLarge: at(theme.bodyLarge, m.bodyLarge),
    bodyMedium: at(theme.bodyMedium, m.bodyMedium),
    bodySmall: at(theme.bodySmall, m.bodySmall),
    labelLarge: at(theme.labelLarge, m.labelLarge),
    labelMedium: at(theme.labelMedium, m.labelMedium),
    labelSmall: at(theme.labelSmall, m.labelSmall),
  );
}

/// A style of [size], where that isn't its theme style's and it shows: a
/// chat's messages, and what's in a bar's title. On Android the size alone.
TextStyle textAt(BuildContext context, double size) {
  if (Theme.of(context).platform != TargetPlatform.iOS) return TextStyle(fontSize: size);
  final (:family, :spacing) = appleLetters(MediaQuery.textScalerOf(context).scale(size));
  return TextStyle(fontSize: size, fontFamily: family, letterSpacing: spacing);
}
