// What the new sigcord shows, just linked, with the old one on this phone:
// bring everything over from it, and that being put in place. Parts of the
// restore screen (backups.dart), which nothing is received before. See
// docs/design/updates.md, "The move".

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'store.dart' show Json;
import 'theme.dart';

/// Why the old app won't bring anything over ([why]: MoveNative.want's), or
/// null for no answer.
String wantWords(String? why) => switch (why) {
      'account' => 'The old sigcord has another Signal account than the one you linked here, so nothing from it can come over.',
      'nothing' => 'The old sigcord has no account, so there’s nothing to bring over.',
      _ => 'The old sigcord didn’t answer. Open it once, then try again.',
    };

/// What "everything" leaves out, said on both apps' screens that have the
/// button. (Which messages it is about, core asks before the copy is made.)
const staysBehind = 'These don’t come along: messages you’ve scheduled or that haven’t been sent, what you’ve typed and not sent, '
    'and App lock.';

/// Bring everything over, from the old app: it's asked, opened, and hands a
/// copy back.
class BringOverOffer extends StatelessWidget {
  const BringOverOffer({super.key, required this.old, required this.onBring, required this.asked, this.error});

  /// MoveNative.old's and ask's answers.
  final Json old;
  final VoidCallback onBring;

  /// The old app has been opened for it.
  final bool asked;
  final String? error;

  @override
  Widget build(BuildContext context) {
    final muted = TextStyle(color: Palette.muted, height: 1.35);
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      Semantics(
        header: true,
        child: Text('Bring everything over?', style: TextStyle(fontSize: 22, fontWeight: FontWeight.w800, color: Palette.header)),
      ),
      const SizedBox(height: 8),
      Text(
        'This one is linked. Your servers, settings and message history are still in the old sigcord on this phone: it opens, makes a '
        'copy and hands it over. What comes for you meanwhile waits here, so nothing is missed.',
        style: TextStyle(color: Palette.text, height: 1.35),
      ),
      const SizedBox(height: 8),
      Text(staysBehind, style: TextStyle(color: Palette.text, height: 1.35)),
      if (old['moved'] == true) ...[
        const SizedBox(height: 8),
        Text('It stopped when you moved before: tap “Use this copy again” there first.', style: TextStyle(color: Palette.text, height: 1.35)),
      ],
      const SizedBox(height: 20),
      FilledButton.icon(
        onPressed: onBring,
        style: FilledButton.styleFrom(padding: const EdgeInsets.symmetric(vertical: 14)),
        icon: const Icon(Icons.drive_file_move_rounded, size: 18),
        label: const Text('Bring everything over'),
      ),
      if (asked && error == null) ...[
        const SizedBox(height: 10),
        Text('Carry on in the old sigcord. If nothing happens there, tap the button again.', style: muted),
      ],
      if (error != null) ...[
        const SizedBox(height: 10),
        Text(error!, style: TextStyle(color: Palette.danger, height: 1.35)),
      ],
      const SizedBox(height: 14),
      Text('You can only do this now, before this one starts.', style: muted),
    ]);
  }
}

/// The old app's copy is here, and goes in by itself; or it couldn't
/// ([error]).
class PuttingInPlace extends StatelessWidget {
  const PuttingInPlace({super.key, required this.error, required this.onAgain, required this.onBring});
  final String? error;
  final VoidCallback onAgain;

  /// Ask the old app for another copy; null: it isn't here any more.
  final VoidCallback? onBring;

  @override
  Widget build(BuildContext context) => Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        const SizedBox(height: 28),
        if (error == null)
          const Center(child: SizedBox(width: 44, height: 44, child: CircularProgressIndicator(strokeWidth: 3)))
        else
          Icon(Icons.error_outline_rounded, size: 56, color: Palette.danger),
        const SizedBox(height: 20),
        Semantics(
          header: true,
          liveRegion: true,
          child: Text(error == null ? 'Putting everything in place…' : 'That didn’t work',
              textAlign: TextAlign.center, style: TextStyle(fontSize: 22, fontWeight: FontWeight.w800, color: Palette.header)),
        ),
        const SizedBox(height: 10),
        if (error != null) ...[
          Text(error!, textAlign: TextAlign.center, style: TextStyle(color: Palette.danger, height: 1.35)),
          const SizedBox(height: 8),
        ],
        Text(
          error == null
              ? 'Your servers, settings and message history from the old sigcord. Then this one starts, and gets what came for you '
                  'meanwhile.'
              : 'The old sigcord still has everything, and works as before.',
          textAlign: TextAlign.center,
          style: TextStyle(color: Palette.muted, height: 1.35),
        ),
        if (error != null) ...[
          const SizedBox(height: 24),
          FilledButton(onPressed: onAgain, style: FilledButton.styleFrom(padding: const EdgeInsets.symmetric(vertical: 14)), child: const Text('Try again')),
          if (onBring != null) ...[
            const SizedBox(height: 10),
            OutlinedButton(
              onPressed: onBring,
              style: OutlinedButton.styleFrom(
                  foregroundColor: Palette.header, side: BorderSide(color: Palette.divider), padding: const EdgeInsets.symmetric(vertical: 14)),
              child: const Text('Ask the old sigcord again'),
            ),
          ],
        ],
      ]);
}
