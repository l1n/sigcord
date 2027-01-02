// Opening the account's encrypted files (docs/design/encryption-at-rest.md).
// Core decides, moves them and words it (guild-ffi at_rest.rs); this shows
// what it says while that takes long or can't be done, on the start screen.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'pure.dart';
import 'theme.dart';


/// Waits until the account's files are open, telling [show] what to show
/// meanwhile (null: nothing). Needs no frame: Android starts us with no
/// window. What passes by itself (a phone not yet unlocked) is tried again
/// every [retry].
Future<void> filesOpen({
  required Future<dynamic> Function(String method, [Map<String, dynamic> args]) call,
  required Stream<Map<String, dynamic>> changes,
  required void Function(Map<String, dynamic>? opening) show,
  Duration retry = const Duration(seconds: 5),
}) async {
  // Listening before asking: a change between the two isn't missed.
  final ticks = StreamController<void>();
  final sub = changes.where((c) => c['type'] == 'opening').listen((_) => ticks.add(null));
  final it = StreamIterator(ticks.stream);
  Timer? again;
  try {
    while (true) {
      final opening = ((await call('status')) as Map)['opening'];
      show(opening == null ? null : Map<String, dynamic>.from(opening as Map));
      if (opening == null) return;
      again?.cancel();
      if ((opening['screen'] as Map?)?['passes'] == true) {
        again = Timer(retry, () => call('at_rest_do', {'do': 'retry'}).ignore());
      }
      if (!await it.moveNext()) return;
    }
  } finally {
    again?.cancel();
    await sub.cancel();
    await it.cancel();
    unawaited(ticks.close());
  }
}

/// What core says while the files aren't open: how far encrypting is, or
/// why they can't be opened, with its buttons.
class OpeningCard extends StatefulWidget {
  const OpeningCard({super.key, required this.opening, required this.onDo});
  final Map<String, dynamic> opening;
  final void Function(String what) onDo;

  @override
  State<OpeningCard> createState() => _OpeningCardState();
}

class _OpeningCardState extends State<OpeningCard> {
  Future<void> _press(String what, String label) async {
    if (what == 'start_over') {
      final sure = await showDialog<bool>(
        context: context,
        builder: (ctx) => AlertDialog(
          scrollable: true,
          title: Text('$label?'),
          content: Text((widget.opening['screen'] as Map)['over_ask'] as String),
          actions: [
            TextButton(onPressed: () => Navigator.pop(ctx, false), child: Text(Pure.button('cancel'))),
            FilledButton(onPressed: () => Navigator.pop(ctx, true), child: Text(label)),
          ],
        ),
      );
      if (sure != true) return;
    }
    widget.onDo(what);
  }

  @override
  Widget build(BuildContext context) {
    final screen = widget.opening['screen'] as Map?;
    if (screen == null) {
      return Column(children: [
        const CircularProgressIndicator(),
        const SizedBox(height: 16),
        Text(widget.opening['busy'] as String? ?? '', textAlign: TextAlign.center, style: TextStyle(color: Palette.muted, height: 1.4)),
      ]);
    }
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      Text(screen['title'] as String,
          textAlign: TextAlign.center, style: TextStyle(color: Palette.header, fontSize: 18, fontWeight: FontWeight.w700)),
      const SizedBox(height: 10),
      Text(screen['text'] as String, textAlign: TextAlign.center, style: TextStyle(color: Palette.muted, height: 1.4)),
      const SizedBox(height: 16),
      for (final (i, b) in (screen['buttons'] as List).cast<Map>().indexed) ...[
        if (i > 0) const SizedBox(height: 8),
        if (i == 0)
          FilledButton(
            onPressed: () => _press(b['do'] as String, b['label'] as String),
            style: FilledButton.styleFrom(backgroundColor: Palette.blurple, padding: const EdgeInsets.symmetric(vertical: 14)),
            child: Text(b['label'] as String),
          )
        else
          OutlinedButton(
            onPressed: () => _press(b['do'] as String, b['label'] as String),
            style: OutlinedButton.styleFrom(
                foregroundColor: Palette.header, side: BorderSide(color: Palette.divider), padding: const EdgeInsets.symmetric(vertical: 14)),
            child: Text(b['label'] as String),
          ),
      ],
    ]);
  }
}
