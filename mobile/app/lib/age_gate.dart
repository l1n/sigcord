// Age-restricted channels: marked "18+", and behind a question (asked once
// per app) before their messages show.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'pure.dart';
import 'store.dart';
import 'theme.dart';

/// A word of these screens, asked of core (guild_core::server_words::gates).
String _w(String key) => Pure.serverWords('gates')[key] as String;

/// The "18+" mark beside an age-restricted channel's name.
class AgeBadge extends StatelessWidget {
  const AgeBadge({super.key});
  @override
  Widget build(BuildContext context) => Tooltip(
        message: _w('marked'),
        child: Container(
          padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 1),
          decoration: BoxDecoration(
            borderRadius: BorderRadius.circular(4),
            border: Border.all(color: Palette.danger.withValues(alpha: 0.8)),
          ),
          child: Text(_w('mark'), style: TextStyle(fontSize: 10.5, fontWeight: FontWeight.w800, color: Palette.danger, height: 1.2)),
        ),
      );
}

/// In place of an age-restricted channel until we say we're 18 or older.
class AgeGate extends StatelessWidget {
  const AgeGate({super.key, required this.store, required this.onBack});
  final GuildStore store;
  final VoidCallback onBack;

  @override
  Widget build(BuildContext context) => ColoredBox(
        color: Palette.on(context).chat,
        child: Center(
          child: SingleChildScrollView(
            padding: const EdgeInsets.all(28),
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 420),
              child: Column(mainAxisSize: MainAxisSize.min, children: [
                Container(
                  width: 88,
                  height: 88,
                  decoration: BoxDecoration(color: Palette.danger.withValues(alpha: 0.15), shape: BoxShape.circle),
                  child: Icon(Icons.no_adult_content_rounded, size: 44, color: Palette.danger),
                ),
                const SizedBox(height: 20),
                Text(_w('title'),
                    textAlign: TextAlign.center, style: TextStyle(fontSize: 20, fontWeight: FontWeight.w800, color: Palette.header)),
                const SizedBox(height: 10),
                Text(_w('ask'),
                    textAlign: TextAlign.center, style: TextStyle(fontSize: 15, color: Palette.text, height: 1.35)),
                const SizedBox(height: 6),
                Text(_w('note'),
                    textAlign: TextAlign.center, style: TextStyle(fontSize: 13, color: Palette.muted)),
                const SizedBox(height: 24),
                Row(children: [
                  Expanded(child: OutlinedButton(onPressed: onBack, child: Text(Pure.button('back')))),
                  const SizedBox(width: 12),
                  Expanded(
                    child: FilledButton(
                      style: FilledButton.styleFrom(backgroundColor: Palette.dangerFill),
                      onPressed: store.confirmAge,
                      child: Text(_w('go_on')),
                    ),
                  ),
                ]),
              ]),
            ),
          ),
        ),
      );
}
