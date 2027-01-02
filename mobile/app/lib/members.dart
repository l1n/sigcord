// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'admin.dart';
import 'dms.dart';
import 'emoji.dart';
import 'profiles.dart';
import 'pure.dart';
import 'removing.dart';
import 'screen_reader.dart' show Said;
import 'store.dart';
import 'theme.dart';

class MemberPanel extends StatelessWidget {
  const MemberPanel({super.key, required this.store});
  final GuildStore store;

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: store,
      builder: (context, _) {
        final m = store.members;
        if (m == null) return const SizedBox();
        final sections = ((m['sections'] as List?) ?? []).cast<Map<String, dynamic>>();
        final canInvite = store.can('invite');
        return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          Container(
            height: 52,
            padding: const EdgeInsets.symmetric(horizontal: 16),
            decoration: BoxDecoration(border: Border(bottom: BorderSide(color: Palette.on(context).rail))),
            child: Row(children: [
              Expanded(
                child: Text(Pure.serverWords('people')['members'] as String, style: TextStyle(fontWeight: FontWeight.w800, fontSize: 16, color: Palette.header)),
              ),
              if (canInvite)
                IconButton(
                  tooltip: Pure.serverWords('people')['invite'] as String,
                  icon: Icon(Icons.person_add_alt_1_rounded, color: Palette.muted),
                  onPressed: () => showInvite(context, store),
                ),
            ]),
          ),
          Expanded(
            child: ListView(padding: const EdgeInsets.only(bottom: 16), children: [
              if (m['removing'] case final Map<String, dynamic> removing) RemovingCard(store: store, view: removing),
              for (final s in sections) ...[
                Padding(
                  padding: const EdgeInsets.fromLTRB(16, 18, 16, 6),
                  child: Semantics(header: true, child: EmojiText(Pure.headed((s['title'] as String).toUpperCase(), (s['members'] as List).length),
                      store: store, ours: true,
                      style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, letterSpacing: 0.3, color: Palette.muted))),
                ),
                for (final mem in (s['members'] as List).cast<Map<String, dynamic>>()) _MemberRow(store: store, m: mem),
              ],
            ]),
          ),
        ]);
      },
    );
  }
}

class _MemberRow extends StatelessWidget {
  const _MemberRow({required this.store, required this.m});
  final GuildStore store;
  final Map<String, dynamic> m;

  @override
  Widget build(BuildContext context) {
    final color = roleColor(m['color']);
    final name = m['name'] as String;
    // Core's: the badge of the highest role that has one (Discord's role
    // icons), and the line under the name.
    final badge = m['badge_emoji'] as String?;
    // Core's words and check: null once it's over.
    final until = m['timed_out_until'] as int?;
    final timedOut = until == null ? null : Pure.timedOutLine(until);
    void open() => showMemberSheet(context, store, m);
    return Said(m['spoken'] as String? ?? name, onTap: open, child: InkWell(
      onTap: open,
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 6),
        child: Row(children: [
          PersonAvatar(
              store: store,
              name: name,
              seed: m['aci'] as String,
              radius: 17,
              color: color,
              presence: m['presence'] as String?,
              ring: Palette.on(context).sidebar),
          const SizedBox(width: 10),
          Expanded(
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
              Row(children: [
                Flexible(
                  child: EmojiText(name,
                      store: store,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(fontWeight: FontWeight.w600, fontSize: 15, color: color ?? Palette.text)),
                ),
                if (badge != null && badge.isNotEmpty) ...[
                  const SizedBox(width: 4),
                  EmojiGlyph(badge, store: store, size: 16),
                ],
                if (m['is_owner'] == true) ...[
                  const SizedBox(width: 4),
                  Tooltip(message: Pure.menuWords['server_owner'] as String, child: EmojiGlyph('👑', store: store, size: 15)),
                ],
                if (timedOut != null) ...[
                  const SizedBox(width: 4),
                  Tooltip(
                    message: timedOut,
                    child: Icon(Icons.timer_off_outlined, size: 15, color: Palette.danger),
                  ),
                ],
              ]),
              EmojiText(
                statusLine(m) ?? (m['sub_line'] as String? ?? ''),
                store: store,
                ours: statusLine(m) == null,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(fontSize: 12, color: Palette.muted),
              ),
            ]),
          ),
        ]),
      ),
    ));
  }
}
