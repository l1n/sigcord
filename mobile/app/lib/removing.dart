// People Signal's groups may still hold though they were taken out of the
// server, on top of the member list until they're out; and on Home, what of
// our own changes isn't finished (core's unfinished.rs). Core says who,
// where, how it's going and whether Try Again helps (removals.rs, on the
// members view); the desktop's removing.rs draws the same.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'emoji.dart' show EmojiText;
import 'store.dart';
import 'theme.dart';

class RemovingCard extends StatelessWidget {
  const RemovingCard({super.key, required this.store, required this.view});
  final GuildStore store;

  /// Core's RemovingView.
  final Json view;

  @override
  Widget build(BuildContext context) {
    final small = TextStyle(fontSize: 13, height: 1.3, color: Palette.text);
    final retry = view['retry'] as String?;
    return Container(
      key: const ValueKey('still-being-removed'),
      margin: const EdgeInsets.fromLTRB(12, 12, 12, 0),
      padding: const EdgeInsets.all(12),
      decoration: BoxDecoration(color: Palette.on(context).wash(Palette.warning, 0x26), borderRadius: BorderRadius.circular(8)),
      child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
        Row(children: [
          Icon(Icons.schedule_rounded, size: 16, color: Palette.warning),
          const SizedBox(width: 6),
          Expanded(child: Text(view['title'] as String, style: TextStyle(fontWeight: FontWeight.w800, fontSize: 14, color: Palette.header))),
        ]),
        for (final p in (view['people'] as List).cast<Json>()) ...[
          const SizedBox(height: 8),
          EmojiText(p['name'] as String, store: store, style: TextStyle(fontWeight: FontWeight.w600, fontSize: 15, color: Palette.header)),
          EmojiText(p['text'] as String, store: store, ours: true, style: small),
        ],
        if (view['more'] case final String more) ...[const SizedBox(height: 4), Text(more, style: small)],
        const SizedBox(height: 8),
        EmojiText(view['note'] as String, store: store, ours: true, style: small),
        if (retry != null) ...[
          const SizedBox(height: 8),
          FilledButton(
            key: const ValueKey('retry-removals'),
            onPressed: () => store.run(() =>
                store.isHome ? store.guild.call('retry_unfinished') : store.guild.call('retry_removals', {'server': store.serverId})),
            child: Text(retry),
          ),
        ],
      ]),
    );
  }
}
