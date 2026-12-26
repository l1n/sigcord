// Edge to edge on Android (docs/design/android-target-sdk.md): the app
// draws behind the status bar, as it always has (app bars and SafeArea pad
// for it), and keeps clear of the navigation bar and the camera cutout here,
// in one place for every screen.

import 'package:flutter/foundation.dart' show TargetPlatform, defaultTargetPlatform;
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

/// Android 15 and later make an app targeting API 35+ edge to edge, with
/// no way out from 36. Earlier versions (10 to 14) are made so too, so
/// every phone gets the one layout, and it can be checked on any of them.
void edgeToEdge() {
  if (defaultTargetPlatform != TargetPlatform.android) return;
  SystemChrome.setEnabledSystemUIMode(SystemUiMode.edgeToEdge);
  _windows ??= _Windows();
}

/// Being edge to edge belongs to the window, and the app outlives those
/// (Native.kt): swiped away while staying connected and opened again, a
/// new one came with a white strip under the app. Each new one is made so
/// too: before a window there's no state, and without one it's detached.
/// (Flutter sends the bars' colours again by itself.)
class _Windows with WidgetsBindingObserver {
  _Windows() {
    WidgetsBinding.instance.addObserver(this);
  }

  AppLifecycleState? _was = WidgetsBinding.instance.lifecycleState;

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    final had = _was != null && _was != AppLifecycleState.detached;
    _was = state;
    if (!had && state != AppLifecycleState.detached) SystemChrome.setEnabledSystemUIMode(SystemUiMode.edgeToEdge);
  }
}

_Windows? _windows;

/// Every screen kept off the navigation bar (at the bottom, or at the side
/// in landscape) and the cutout, as they were before Android made us edge
/// to edge: the app sits in a [SafeArea] for the bottom and sides, on the
/// theme's background, which shows through the see-through bar. One
/// wrapper rather than each screen's own padding, so none is missed (many
/// lists pad themselves and would end under the bar). With the keyboard
/// up there's no bottom padding: the keyboard covers the bar, and screens
/// make room for it as before. The bar's buttons get the theme's contrast
/// (light on a dark theme). Wraps the whole app, so its style is the one at
/// the bottom of the screen, where the bar is; app bars set the status
/// bar's at the top.
class SystemBars extends StatelessWidget {
  const SystemBars({super.key, required this.child});

  final Widget child;

  /// While more than nothing, the screen showing draws behind the bars
  /// itself and keeps its own things clear of them (the friend map).
  static final through = ValueNotifier(0);

  @override
  Widget build(BuildContext context) {
    if (defaultTargetPlatform != TargetPlatform.android) return child;
    final theme = Theme.of(context);
    final dark = theme.brightness == Brightness.dark;
    return AnnotatedRegion<SystemUiOverlayStyle>(
      value: SystemUiOverlayStyle(
        systemNavigationBarColor: const Color(0x00000000),
        systemNavigationBarDividerColor: const Color(0x00000000),
        systemNavigationBarIconBrightness: dark ? Brightness.light : Brightness.dark,
        // Our background is behind it: no scrim over that.
        systemNavigationBarContrastEnforced: false,
      ),
      child: ColoredBox(
        color: theme.scaffoldBackgroundColor,
        child: ValueListenableBuilder(
          valueListenable: through,
          builder: (context, n, child) => SafeArea(top: false, bottom: n == 0, left: n == 0, right: n == 0, child: child!),
          child: child,
        ),
      ),
    );
  }
}
