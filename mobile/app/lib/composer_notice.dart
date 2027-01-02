// A composer's own notices (a pasted picture's, a picked file's): a line at
// the top of the composer for a few seconds, among its other lines (what
// waits to be sent, the edit, the reply), as the desktop shows its notices
// just above its composer. They were SnackBars, which sit over the bottom
// of the screen: with the keyboard up that's the box itself, so "Edits can
// only change text..." hid the edit being typed (docs/design/sending-files.md,
// Pasting pictures).

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'theme.dart';
import 'pure.dart';

/// What a composer has to say just now; it goes after [lasts], or ✕.
class ComposerNotice extends ChangeNotifier {
  /// As long as the desktop's notice stays.
  static const lasts = Duration(seconds: 7);

  String? _text;
  Timer? _timer;

  String? get text => _text;

  void show(String text) {
    _text = text;
    _timer?.cancel();
    _timer = Timer(lasts, clear);
    notifyListeners();
  }

  void clear() {
    _timer?.cancel();
    _timer = null;
    if (_text == null) return;
    _text = null;
    notifyListeners();
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }
}

/// [notice] as a line, in the style of the composer's other lines; nothing
/// while it has nothing to say. Read out when it appears, as a SnackBar is.
class ComposerNoticeLine extends StatelessWidget {
  const ComposerNoticeLine({super.key, required this.notice});
  final ComposerNotice notice;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
        listenable: notice,
        builder: (context, _) {
          final t = notice.text;
          if (t == null) return const SizedBox.shrink();
          return Semantics(
            liveRegion: true,
            child: Container(
              key: const ValueKey('composer-notice'),
              color: Palette.on(context).sidebar,
              padding: const EdgeInsets.fromLTRB(16, 6, 4, 6),
              child: Row(children: [
                Icon(Icons.info_outline_rounded, size: 16, color: Palette.blurple),
                const SizedBox(width: 8),
                Expanded(child: Text(t, style: TextStyle(color: Palette.text))),
                IconButton(tooltip: Pure.chat('composer', 'dismiss'), icon: const Icon(Icons.close, size: 18), onPressed: notice.clear),
              ]),
            ),
          );
        },
      );
}
