// Waits that don't stay silent. A button that only goes grey tells nobody
// anything: not the person, and not us when they report it. On the first
// iPhones "Link your Signal account" did just that (a release had lost a
// function, and nothing said so).

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'debug_log.dart' show NativeLog;
import 'pure.dart';
import 'theme.dart';

/// [f], or an error for the person when it hasn't come [within] the time.
/// Should it come after all, [late] puts it away.
Future<T> orSay<T>(Future<T> f, String error, {Duration within = const Duration(seconds: 30), void Function(T)? late}) =>
    f.timeout(within, onTimeout: () {
      f.then((v) => late?.call(v)).ignore();
      throw NeverCame(error);
    });

class NeverCame implements Exception {
  const NeverCame(this.text);
  final String text;
  @override
  String toString() => text;
}

/// A spinner that after some seconds says what it waits for, and after half
/// a minute what to do about it.
class SlowWait extends StatefulWidget {
  const SlowWait(this.what, {super.key, required this.log, this.again, this.color, this.beside = false, this.spins = true});

  /// "Opening your messages…"
  final String what;

  /// The same for the debug log, whatever language that's in ("opening").
  final String log;

  /// Starts it over, where that's possible.
  final VoidCallback? again;

  /// The words': the theme's, unless said.
  final Color? color;

  /// A small spinner, with the words beside it from the start.
  final bool beside;

  /// Something else turns already: only the words.
  final bool spins;

  static const slow = Duration(seconds: 5), stuck = Duration(seconds: 30);

  @override
  State<SlowWait> createState() => _SlowWaitState();
}

class _SlowWaitState extends State<SlowWait> {
  bool slow = false, stuck = false;
  final _timers = <Timer>[];

  @override
  void initState() {
    super.initState();
    _timers
      ..add(Timer(SlowWait.slow, () => setState(() => slow = true)))
      ..add(Timer(SlowWait.stuck, () {
        NativeLog.log(2, 'wait', 'after ${SlowWait.stuck.inSeconds}s still: ${widget.log}');
        setState(() => stuck = true);
      }));
  }

  @override
  void dispose() {
    for (final t in _timers) {
      t.cancel();
    }
    super.dispose();
  }

  String get _words => stuck ? Pure.sentences([widget.what, Pure.start(widget.again == null ? 'too_long' : 'too_long_or_again')]) : widget.what;

  Widget _said() => Semantics(
        liveRegion: true,
        child: Text(_words, textAlign: TextAlign.center, style: TextStyle(color: widget.color ?? Palette.muted, height: 1.4)),
      );

  @override
  Widget build(BuildContext context) => Column(mainAxisSize: MainAxisSize.min, children: [
        if (widget.beside)
          Row(mainAxisSize: MainAxisSize.min, children: [
            const SizedBox(width: 18, height: 18, child: CircularProgressIndicator(strokeWidth: 2.4)),
            const SizedBox(width: 10),
            Flexible(child: _said()),
          ])
        else ...[
          if (widget.spins) const CircularProgressIndicator(),
          if (slow) Padding(padding: EdgeInsets.only(top: widget.spins ? 12 : 0), child: _said()),
        ],
        if (stuck && widget.again != null)
          Padding(padding: const EdgeInsets.only(top: 12), child: FilledButton(onPressed: widget.again, child: Text(Pure.start('try_again')))),
      ]);
}
