// A screen that's up only while there's something for it to show: a call's,
// a group's ring (call_ui.dart; docs/design/calls.md, The call screen goes
// with its call).

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/scheduler.dart' show SchedulerBinding;

import 'calls.dart';

/// Over everything while [wanted], which is asked again each time [calls]
/// change, from the moment it's pushed. The route asks, not the screen on
/// it: that isn't built before the next frame, and none is drawn while the
/// app's in the background, where a call can ring, end and be forgotten.
class CallRoute extends PageRouteBuilder<void> {
  CallRoute({required this.calls, required this.wanted, required Widget screen, required super.transitionsBuilder})
      : super(pageBuilder: (_, __, ___) => screen, transitionDuration: const Duration(milliseconds: 220));

  final CallController calls;
  final bool Function() wanted;

  @override
  void install() {
    super.install();
    calls.addListener(_changed);
  }

  @override
  void dispose() {
    calls.removeListener(_changed);
    super.dispose();
  }

  /// Not wanted: it goes itself, never what's over it (a sheet, a menu,
  /// another call's screen). Faded out where that's seen; in the background
  /// at once, or the app would open on the last of it.
  void _changed() {
    if (!isActive || wanted()) return;
    isCurrent && SchedulerBinding.instance.framesEnabled ? navigator!.pop() : navigator!.removeRoute(this);
  }
}
