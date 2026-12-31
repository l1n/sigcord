// What the composer's place says while something holds our messages back,
// in core's words (guild_core::composer_note), as the desktop draws them:
// a timeout's gate in place of the box, naming the server, and slowmode's
// note beside it, with the exempt note for someone who manages channels.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'pure.dart';
import 'theme.dart';

/// In place of the composer while we're timed out in [server] until [until].
class TimeoutGate extends StatelessWidget {
  const TimeoutGate({super.key, required this.until, required this.server});
  final DateTime until;
  final String server;

  @override
  Widget build(BuildContext context) {
    final g = Pure.timeoutGate(until.millisecondsSinceEpoch, server);
    return SafeArea(
      top: false,
      child: Container(
        key: const ValueKey('timeout-gate'),
        color: Palette.on(context).sidebar,
        padding: const EdgeInsets.fromLTRB(16, 12, 16, 12),
        child: Row(children: [
          Icon(Icons.timer_off_outlined, color: Palette.danger, size: 20),
          const SizedBox(width: 10),
          Expanded(
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
              Text(g['title'] as String, style: TextStyle(color: Palette.header, fontWeight: FontWeight.w700)),
              const SizedBox(height: 2),
              Text(g['body'] as String, style: TextStyle(color: Palette.muted, fontSize: 13)),
            ]),
          ),
        ]),
      ),
    );
  }
}

/// Slowmode's note over the composer's right end, as the desktop has it
/// under its box: the wait while it lasts, else that it's on (and that it
/// doesn't hold someone who manages channels). A long press says what it
/// is. [note] is core's (Pure.slowmodeNote).
class SlowmodeNoteLine extends StatelessWidget {
  const SlowmodeNoteLine({super.key, required this.note});
  final Map<String, dynamic> note;

  @override
  Widget build(BuildContext context) {
    final waiting = note['waiting'] == true;
    return Padding(
      key: const ValueKey('slowmode-note'),
      padding: const EdgeInsets.fromLTRB(16, 2, 16, 0),
      child: Align(
        alignment: Alignment.centerRight,
        child: Tooltip(
          message: note['tip'] as String,
          triggerMode: TooltipTriggerMode.longPress,
          child: Row(mainAxisSize: MainAxisSize.min, children: [
            Icon(Icons.timer_outlined, size: 14, color: Palette.muted),
            const SizedBox(width: 4),
            Flexible(
              child: Text(
                note['text'] as String,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(fontSize: 12, color: waiting ? Palette.text : Palette.muted, fontWeight: waiting ? FontWeight.w600 : null),
              ),
            ),
          ]),
        ),
      ),
    );
  }
}
