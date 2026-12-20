// Viewed receipts (see DESIGN.md, Viewed receipts). Our view-once media and
// voice messages say "Viewed" or "Played" under them once someone has
// opened or played them; in a group it says who, and a tap lists everyone
// (Signal's message details list them under "Viewed by"). Playing someone
// else's voice message tells the core, which tells them, once, as the
// account's read-receipt setting allows.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'store.dart';
import 'theme.dart';

/// A message's viewed mark: {played, label, by}, on ours only.
Json? viewedOf(Json msg) => msg['viewed'] is Map ? (msg['viewed'] as Map).cast<String, dynamic>() : null;

/// Someone's voice message started playing here (the core ignores ours,
/// and any second play).
Future<void> reportPlayed(GuildStore store, Json? msg) async {
  if (msg == null || msg['is_me'] == true) return;
  try {
    await store.guild.call('viewed', {'group': msg['group'], 'author': msg['author'], 'sent_at': msg['sent_at']});
  } catch (_) {
    // A receipt that can't be sent isn't worth a notice.
  }
}

/// "Played by Ada" under one of ours.
class ViewedMark extends StatelessWidget {
  const ViewedMark({super.key, required this.viewed});
  final Json viewed;

  @override
  Widget build(BuildContext context) {
    final played = viewed['played'] == true;
    final label = viewed['label'] as String? ?? (played ? 'Played' : 'Viewed');
    final by = ((viewed['by'] as List?) ?? const []).cast<String>();
    final verb = played ? 'Played by' : 'Viewed by';
    return Padding(
      padding: const EdgeInsets.only(top: 4),
      child: Semantics(
        button: by.length > 1,
        label: by.isEmpty ? label : '$verb ${by.join(', ')}',
        excludeSemantics: true,
        child: InkWell(
          key: const ValueKey('viewed-mark'),
          borderRadius: BorderRadius.circular(6),
          onTap: by.length > 1 ? () => _showWho(context, verb, by) : null,
          child: Padding(
            padding: const EdgeInsets.symmetric(vertical: 2),
            child: Row(mainAxisSize: MainAxisSize.min, children: [
              Icon(played ? Icons.headphones_rounded : Icons.visibility_outlined, size: 13, color: Palette.muted),
              const SizedBox(width: 4),
              Flexible(child: Text(label, maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 12, color: Palette.muted))),
            ]),
          ),
        ),
      ),
    );
  }
}

Future<void> _showWho(BuildContext context, String verb, List<String> by) => showModalBottomSheet<void>(
      context: context,
      builder: (ctx) => SafeArea(
        child: ListView(shrinkWrap: true, children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 16, 16, 8),
            child: Text(verb, style: TextStyle(fontWeight: FontWeight.w700, fontSize: 16, color: Palette.header)),
          ),
          for (final name in by) ListTile(dense: true, leading: const Icon(Icons.person_outline_rounded), title: Text(name)),
        ]),
      ),
    );
