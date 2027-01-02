// What the new sigcord shows, just linked, with the old one on this phone:
// bring everything over from it, and that being put in place. Parts of the
// restore screen (backups.dart), which nothing is received before. See
// docs/design/updates.md, "The move".

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'pure.dart';
import 'store.dart' show Json;
import 'theme.dart';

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
        child: Text(Pure.moveNew('bring_title'), style: TextStyle(fontSize: 22, fontWeight: FontWeight.w800, color: Palette.header)),
      ),
      const SizedBox(height: 8),
      Text(
        Pure.moveNew('about_bringing'),
        style: TextStyle(color: Palette.text, height: 1.35),
      ),
      const SizedBox(height: 8),
      Text(Pure.moveNew('stays_behind'), style: TextStyle(color: Palette.text, height: 1.35)),
      if (old['moved'] == true) ...[
        const SizedBox(height: 8),
        Text(Pure.moveWords['use_again_first'] as String, style: TextStyle(color: Palette.text, height: 1.35)),
      ],
      const SizedBox(height: 20),
      FilledButton.icon(
        onPressed: onBring,
        style: FilledButton.styleFrom(padding: const EdgeInsets.symmetric(vertical: 14)),
        icon: const Icon(Icons.drive_file_move_rounded, size: 18),
        label: Text(Pure.moveNew('bring')),
      ),
      if (asked && error == null) ...[
        const SizedBox(height: 10),
        Text(Pure.moveNew('carry_on_there'), style: muted),
      ],
      if (error != null) ...[
        const SizedBox(height: 10),
        Text(error!, style: TextStyle(color: Palette.danger, height: 1.35)),
      ],
      const SizedBox(height: 14),
      Text(Pure.moveNew('only_now'), style: muted),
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
          child: Text(Pure.moveNew(error == null ? 'putting' : 'didnt_work'),
              textAlign: TextAlign.center, style: TextStyle(fontSize: 22, fontWeight: FontWeight.w800, color: Palette.header)),
        ),
        const SizedBox(height: 10),
        if (error != null) ...[
          Text(error!, textAlign: TextAlign.center, style: TextStyle(color: Palette.danger, height: 1.35)),
          const SizedBox(height: 8),
        ],
        Text(
          Pure.moveNew(error == null ? 'about_putting' : 'old_has_it'),
          textAlign: TextAlign.center,
          style: TextStyle(color: Palette.muted, height: 1.35),
        ),
        if (error != null) ...[
          const SizedBox(height: 24),
          FilledButton(onPressed: onAgain, style: FilledButton.styleFrom(padding: const EdgeInsets.symmetric(vertical: 14)), child: Text(Pure.start('try_again'))),
          if (onBring != null) ...[
            const SizedBox(height: 10),
            OutlinedButton(
              onPressed: onBring,
              style: OutlinedButton.styleFrom(
                  foregroundColor: Palette.header, side: BorderSide(color: Palette.divider), padding: const EdgeInsets.symmetric(vertical: 14)),
              child: Text(Pure.moveNew('ask_again')),
            ),
          ],
        ],
      ]);
}
