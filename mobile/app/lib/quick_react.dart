// Discord's double-tap to react: two quick taps on a message put the quick
// reaction on it (the first of the actions sheet's), or take ours back.
//
// It never holds up a single tap. Flutter's double-tap recognizer holds the
// gesture arena until a second tap could come, so every tap inside the
// message (a link, a spoiler, a mention, the quote, an image, a poll, a
// button) would wait 300 ms for it. Here each tap is an ordinary tap that
// only counts when nothing inside the message took it: what's inside joins
// the arena first and wins the moment the finger lifts, as before. Long
// press, swipe to reply, the trays and scrolling win as they always did.

import 'dart:async';

import 'package:flutter/gestures.dart' show kDoubleTapSlop;
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

class DoubleTapToReact extends StatefulWidget {
  const DoubleTapToReact({super.key, required this.onDoubleTap, required this.child});

  /// Null: off (deleted, can't react here, a list of pins).
  final VoidCallback? onDoubleTap;
  final Widget child;

  /// From one tap lifting to the next lifting: Flutter's double-tap
  /// timeout (300 ms, to the second press), plus that press.
  static const within = Duration(milliseconds: 400);

  @override
  State<DoubleTapToReact> createState() => _DoubleTapToReactState();
}

class _DoubleTapToReactState extends State<DoubleTapToReact> {
  /// Where the first tap was, until the second is too late.
  Offset? _first;
  Timer? _late;

  @override
  void dispose() {
    _late?.cancel();
    super.dispose();
  }

  void _tapped(TapUpDetails d) {
    final first = _first;
    _late?.cancel();
    if (first != null && (d.globalPosition - first).distance <= kDoubleTapSlop) {
      _first = null;
      HapticFeedback.lightImpact();
      widget.onDoubleTap?.call();
      return;
    }
    _first = d.globalPosition;
    _late = Timer(DoubleTapToReact.within, () => _first = null);
  }

  // The same tree on or off, so the message isn't rebuilt from scratch
  // (its revealed spoilers kept) when reacting becomes allowed or not.
  @override
  Widget build(BuildContext context) => GestureDetector(
        behavior: HitTestBehavior.opaque,
        // One tap does nothing: a screen reader is offered the reaction by
        // name instead (messages.dart).
        excludeFromSemantics: true,
        onTapUp: widget.onDoubleTap == null ? null : _tapped,
        child: widget.child,
      );
}
