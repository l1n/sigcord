// Edge to edge on Android (docs/design/android-target-sdk.md): the app
// draws behind the status bar, as it always has (app bars and SafeArea pad
// for it), and keeps clear of the navigation bar and the camera cutout here,
// in one place for every screen.

import 'dart:async' show scheduleMicrotask;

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
/// make room for it as before. The bar's buttons, and on both systems the
/// clock, get the theme's contrast (light on a dark theme): it wraps the
/// whole app, so its style is the one wherever nothing else has its own, as
/// an app bar has for the clock.
class SystemBars extends StatelessWidget {
  const SystemBars({super.key, required this.child});

  final Widget child;

  /// While more than nothing, the screen showing draws behind the bars
  /// itself and keeps its own things clear of them (the friend map).
  static final through = ValueNotifier(0);

  /// What shows behind the bars instead of the theme's background, while a
  /// screen that says so is up ([BehindBars]).
  static final _behind = ValueNotifier<_Behind>(_plain);

  @override
  Widget build(BuildContext context) {
    final android = defaultTargetPlatform == TargetPlatform.android;
    return ValueListenableBuilder(
      valueListenable: _behind,
      builder: (context, behind, child) => android ? _bars(context, behind, child!) : AnnotatedRegion(value: _on(context, behind.color), child: child!),
      child: child,
    );
  }

  /// The bars over [color], or the theme's background. Without a word from
  /// us the clock stays as the last screen had it: dark on black over a
  /// story, white on white in the open tray once a light theme came on.
  static SystemUiOverlayStyle _on(BuildContext context, Color? color) {
    final dark = (color == null ? Theme.of(context).brightness : ThemeData.estimateBrightnessForColor(color)) == Brightness.dark;
    final ink = dark ? Brightness.light : Brightness.dark;
    // An iPhone is told what's behind the clock, not how it looks.
    if (defaultTargetPlatform != TargetPlatform.android) return SystemUiOverlayStyle(statusBarBrightness: dark ? Brightness.dark : Brightness.light);
    return SystemUiOverlayStyle(
      // Flutter veils it on Android 14 and before unless told not to (an app
      // bar tells it), and 15 has none.
      statusBarColor: const Color(0x00000000),
      statusBarIconBrightness: ink,
      systemNavigationBarColor: const Color(0x00000000),
      systemNavigationBarDividerColor: const Color(0x00000000),
      systemNavigationBarIconBrightness: ink,
      // Our background is behind it: no scrim over that.
      systemNavigationBarContrastEnforced: false,
    );
  }

  Widget _bars(BuildContext context, _Behind up, Widget child) {
    final theme = Theme.of(context);
    final (:color, :foot, :under) = up;
    final bars = MediaQuery.paddingOf(context);
    return AnnotatedRegion(
      value: _on(context, color),
      child: ColoredBox(
        color: color ?? theme.scaffoldBackgroundColor,
        child: Stack(fit: StackFit.expand, children: [
          Positioned(left: bars.left, right: bars.right, bottom: 0, height: bars.bottom, child: foot ?? const SizedBox.shrink()),
          ValueListenableBuilder(
            valueListenable: through,
            builder: (context, n, child) => SafeArea(top: false, bottom: n == 0 && !under, left: n == 0, right: n == 0, child: child!),
            child: child,
          ),
        ]),
      ),
    );
  }
}

/// A colour for all of what's behind the bars, what's drawn over it under
/// the screen's foot, and whether the screen goes on under the lower bar
/// itself.
typedef _Behind = ({Color? color, Widget? foot, bool under});
const _Behind _plain = (color: null, foot: null, under: false);

/// A screen of [color] to its edges whatever the theme (a picture on black,
/// a call): the phone's bars are on it too, and not on a strip of the
/// theme's, while it's the screen showing. Or a screen of several, whose
/// [foot] is what goes on under it, as wide as it is (the trays). Or one
/// that draws [under] the lower bar itself, and keeps its own things clear
/// of it as every screen does on an iPhone (a chat's wallpaper).
class BehindBars extends StatefulWidget {
  const BehindBars({super.key, this.color, this.foot, this.under = false, required this.child});

  final Color? color;
  final Widget? foot;
  final bool under;
  final Widget child;

  @override
  State<BehindBars> createState() => _BehindBarsState();
}

class _BehindBarsState extends State<BehindBars> {
  static final _up = <_BehindBarsState, _Behind>{};
  ModalRoute<Object?>? _route;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final route = ModalRoute.of(context);
    if (route != _route) {
      _route?.animation?.removeStatusListener(_moved);
      _route = route;
      route?.animation?.addStatusListener(_moved);
    }
    // Something was put over us, or taken away.
    WidgetsBinding.instance.addPostFrameCallback((_) => _tell());
  }

  @override
  void didUpdateWidget(BehindBars old) {
    super.didUpdateWidget(old);
    if (old.color != widget.color || old.foot != widget.foot || old.under != widget.under) WidgetsBinding.instance.addPostFrameCallback((_) => _tell());
  }

  void _moved(AnimationStatus _) => _tell();

  void _tell() {
    // (The app lock stops the app's tickers while it's over it.)
    var on = mounted && _route != null && (_route!.animation?.isForwardOrCompleted ?? true) && TickerMode.valuesOf(context).enabled;
    // A menu or a sheet over us leaves us showing.
    if (on && !_route!.isCurrent) {
      Navigator.of(context).popUntil((top) {
        on = top is PopupRoute;
        return true;
      });
    }
    _set(on);
  }

  void _set(bool on) {
    final now = (color: widget.color, foot: widget.foot, under: widget.under);
    if (on ? _up[this] == now : !_up.containsKey(this)) return;
    on ? _up[this] = now : _up.remove(this);
    SystemBars._behind.value = _up.values.lastOrNull ?? _plain;
  }

  @override
  void dispose() {
    _route?.animation?.removeStatusListener(_moved);
    // Not while the tree's being taken down.
    scheduleMicrotask(() => _set(false));
    super.dispose();
  }

  /// Our own word on the clock: the chat is still drawn under a picture, and
  /// its app bar's would count.
  @override
  Widget build(BuildContext context) => AnnotatedRegion(value: SystemBars._on(context, widget.color), child: widget.child);
}
