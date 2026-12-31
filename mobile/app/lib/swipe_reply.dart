// Discord's swipe to reply: drag a message left and a reply arrow comes in
// from the edge; let go past the mark and the message is quoted into the
// composer. Only leftward drags are the message's: a rightward one goes on
// to the trays (trays.dart), and long-press still opens the actions.

import 'dart:math' as math;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'theme.dart';
import 'trays.dart' show SideDragRecognizer;

class SwipeToReply extends StatefulWidget {
  const SwipeToReply({super.key, required this.child, required this.onReply, this.enabled = true});
  final Widget child;
  final VoidCallback onReply;

  /// Off for what can't be replied to (deleted, a call, no posting here).
  final bool enabled;

  /// How far to pull before letting go replies.
  static const mark = 64.0;

  @override
  State<SwipeToReply> createState() => _SwipeToReplyState();
}

class _SwipeToReplyState extends State<SwipeToReply> with SingleTickerProviderStateMixin {
  /// How far the finger has pulled (≤ 0), and how far the message shows it.
  double _pull = 0;
  double _shown = 0;
  double _from = 0;
  bool _armed = false;

  /// Slides it back; made on the first swipe, as most messages never are.
  AnimationController? _back;

  @override
  void didUpdateWidget(SwipeToReply oldWidget) {
    super.didUpdateWidget(oldWidget);
    // Turned off mid-swipe: its recognizer is gone, so put the message back.
    if (!widget.enabled && _shown != 0) {
      _back?.stop();
      _pull = _shown = 0;
      _armed = false;
    }
  }

  @override
  void dispose() {
    _back?.dispose();
    super.dispose();
  }

  void _start() {
    _back?.stop();
    _pull = _shown;
  }

  void _update(double dx) {
    _pull = math.min(0, _pull + dx);
    final far = -_pull;
    // Past the mark it gives, like a rubber band.
    final shown = far <= SwipeToReply.mark ? far : SwipeToReply.mark + (far - SwipeToReply.mark) * 0.3;
    final armed = far >= SwipeToReply.mark;
    if (armed && !_armed) HapticFeedback.lightImpact();
    setState(() {
      _shown = -math.min(shown, SwipeToReply.mark * 1.6);
      _armed = armed;
    });
  }

  void _end(double _) {
    if (_armed) widget.onReply();
    _armed = false;
    _pull = 0;
    _from = _shown;
    final back = _back ??= AnimationController(vsync: this, duration: const Duration(milliseconds: 180))
      ..addListener(() => setState(() => _shown = _from * (1 - Curves.easeOutCubic.transform(_back!.value))));
    back.forward(from: 0);
  }

  @override
  Widget build(BuildContext context) {
    final t = (-_shown / SwipeToReply.mark).clamp(0.0, 1.0);
    final on = Palette.on(context);
    // The same tree whether on or off, so the message isn't rebuilt from
    // scratch when posting opens or closes (slowmode does, every second).
    return RawGestureDetector(
      gestures: {
        if (widget.enabled)
          SideDragRecognizer: GestureRecognizerFactoryWithHandlers<SideDragRecognizer>(
            () => SideDragRecognizer(debugOwner: this),
            (r) => r
              ..canStart = ((dx) => dx < 0)
              ..gestureSettings = MediaQuery.maybeGestureSettingsOf(context)
              ..onStart = _start
              ..onUpdate = _update
              ..onEnd = _end,
          ),
      },
      // Passthrough: the message is laid out exactly as without us.
      child: Stack(fit: StackFit.passthrough, children: [
        Transform.translate(offset: Offset(_shown, 0), child: widget.child),
        if (_shown != 0)
          Positioned(
            top: 0,
            bottom: 0,
            // In the gap the message leaves, coming in with it.
            right: math.max(4, (-_shown - 32) / 2),
            child: IgnorePointer(
              child: Center(
                child: Opacity(
                  opacity: t,
                  child: Transform.scale(
                    scale: _armed ? 1 : 0.6 + 0.3 * t,
                    child: CircleAvatar(
                      key: const ValueKey('swipe-reply-icon'),
                      radius: 16,
                      backgroundColor: _armed ? Palette.accent : on.alone(on.input),
                      child: Icon(Icons.reply_rounded, size: 18, color: _armed ? Palette.onAccent : Palette.muted),
                    ),
                  ),
                ),
              ),
            ),
          ),
      ]),
    );
  }
}
