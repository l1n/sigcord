// A server's audit log: who changed what, newest first (guild-core keeps
// it from the signed manifest history). For the owner and Manage Server.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'emoji.dart';
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

Future<void> showAuditLog(BuildContext context, GuildStore store) =>
    Navigator.of(context).push(MaterialPageRoute(builder: (_) => AuditLogScreen(store: store)));

/// An entry's icon (core gives its words: AuditView's verb, target_label,
/// reason_label, detail_label and group).
IconData auditIcon(String kind) => switch (kind) {
      'server_update' => Icons.settings_rounded,
      'owner_transfer' => Icons.workspace_premium_rounded,
      'channel_create' => Icons.add_comment_rounded,
      'channel_update' => Icons.edit_note_rounded,
      'channel_delete' => Icons.speaker_notes_off_rounded,
      'category_create' => Icons.create_new_folder_rounded,
      'category_update' => Icons.folder_rounded,
      'category_delete' => Icons.folder_delete_rounded,
      'role_create' => Icons.shield_rounded,
      'role_update' => Icons.shield_outlined,
      'role_delete' => Icons.remove_moderator_rounded,
      'member_add' => Icons.person_add_alt_1_rounded,
      'member_leave' => Icons.logout_rounded,
      'member_kick' => Icons.logout_rounded,
      'member_ban' => Icons.gavel_rounded,
      'member_unban' => Icons.gavel_outlined,
      'member_role_add' => Icons.add_moderator_rounded,
      'member_role_remove' => Icons.remove_moderator_outlined,
      'member_nickname' => Icons.badge_rounded,
      'member_timeout' => Icons.timer_off_outlined,
      'member_timeout_remove' => Icons.timer_outlined,
      'emoji_create' => Icons.add_reaction_rounded,
      'emoji_delete' => Icons.emoji_emotions_outlined,
      'sticker_update' => Icons.sticky_note_2_outlined,
      'event_create' => Icons.event_rounded,
      'event_update' => Icons.edit_calendar_rounded,
      'event_cancel' => Icons.event_busy_rounded,
      'event_delete' => Icons.event_busy_outlined,
      'thread_create' => Icons.forum_rounded,
      'thread_update' => Icons.forum_outlined,
      'thread_archive' => Icons.inventory_2_outlined,
      'thread_unarchive' => Icons.unarchive_outlined,
      'thread_delete' => Icons.delete_outline_rounded,
      'vanity_update' => Icons.alternate_email_rounded,
      'listing_update' => Icons.explore_outlined,
      'directory_create' => Icons.explore_rounded,
      'directory_delete' => Icons.explore_off_outlined,
      'invites_update' => Icons.link_rounded,
      'invite_limits_update' => Icons.timer_outlined,
      'invite_create' => Icons.add_link_rounded,
      'invite_delete' => Icons.link_off_rounded,
      'automod_update' => Icons.shield_outlined,
      'onboarding_update' => Icons.checklist_rounded,
      'rules_update' => Icons.rule_rounded,
      'follow_create' => Icons.campaign_rounded,
      'follow_delete' => Icons.campaign_outlined,
      'webhook_create' => Icons.webhook_rounded,
      'webhook_delete' => Icons.webhook_outlined,
      _ => Icons.history_rounded,
    };

class AuditLogScreen extends StatefulWidget {
  const AuditLogScreen({super.key, required this.store});
  final GuildStore store;
  @override
  State<AuditLogScreen> createState() => _AuditLogScreenState();
}

class _AuditLogScreenState extends State<AuditLogScreen> {
  late Future<List<Json>> log = _load();
  String filter = '';

  Future<List<Json>> _load() async =>
      ((await widget.store.guild.call('audit_log', {'server': widget.store.serverId})) as List).cast<Json>();

  @override
  Widget build(BuildContext context) {
    final store = widget.store;
    // Core's words, the computer's log's too.
    final words = Pure.auditLogWords;
    return Scaffold(
      appBar: AppBar(title: Text(words['title'] as String)),
      body: FutureBuilder<List<Json>>(
        future: log,
        builder: (context, snap) {
          if (snap.hasError) return Center(child: Text('${snap.error}', style: TextStyle(color: Palette.muted)));
          final all = snap.data;
          if (all == null) return const Center(child: CircularProgressIndicator());
          // Core's groups, in its order, every one (as Discord lists every
          // action, and the computer's log).
          final groups = Pure.auditGroups();
          final shown = filter.isEmpty ? all : all.where((e) => (e['group'] as String? ?? 'server') == filter).toList();
          return RefreshIndicator(
            onRefresh: () async {
              final f = _load();
              setState(() => log = f);
              await f;
            },
            child: ListView(children: [
              SizedBox(
                height: 48,
                child: ListView(scrollDirection: Axis.horizontal, padding: const EdgeInsets.fromLTRB(12, 8, 12, 4), children: [
                  for (final (key, label) in [('', words['all'] as String), for (final g in groups) (g['key'] as String, g['label'] as String)])
                    Padding(
                      padding: const EdgeInsets.only(right: 6),
                      child: ChoiceChip(
                        label: Text(label),
                        selected: filter == key,
                        onSelected: (_) => setState(() => filter = key),
                      ),
                    ),
                ]),
              ),
              if (shown.isEmpty)
                Padding(
                  padding: const EdgeInsets.all(32),
                  child: Text((all.isEmpty ? words['empty'] : words['empty_filtered']) as String,
                      textAlign: TextAlign.center, style: TextStyle(color: Palette.muted)),
                ),
              for (final e in shown) _row(store, e),
            ]),
          );
        },
      ),
    );
  }

  Widget _row(GuildStore store, Json e) {
    final kind = e['kind'] as String? ?? '';
    final icon = auditIcon(kind);
    final by = e['by_name'] as String? ?? '';
    // Core's words; a detail ending in a time leaves the time to us.
    final verb = e['verb'] as String? ?? '';
    final target = e['target_label'] as String? ?? '';
    // A moderator's reason ends the line, right after the target.
    final why = e['reason_label'] as String? ?? '';
    final at = e['detail_time'] as int?;
    final detail = [e['detail_label'] as String? ?? '', if (at != null) Pure.whenLabel(at)].where((s) => s.isNotEmpty).join(' ');
    return ListTile(
      leading: CircleAvatar(radius: 18, backgroundColor: Palette.input, child: Icon(icon, size: 19, color: Palette.text)),
      title: Text.rich(
        TextSpan(children: [
          WidgetSpan(
            alignment: PlaceholderAlignment.baseline,
            baseline: TextBaseline.alphabetic,
            child: EmojiText(by, store: store, style: TextStyle(fontWeight: FontWeight.w700, color: Palette.header)),
          ),
          TextSpan(text: ' $verb ', style: TextStyle(color: Palette.text)),
          if (target.isNotEmpty)
            WidgetSpan(
              alignment: PlaceholderAlignment.baseline,
              baseline: TextBaseline.alphabetic,
              child: EmojiText(target, store: store, style: TextStyle(fontWeight: FontWeight.w700, color: Palette.header)),
            ),
          if (why.isNotEmpty) TextSpan(text: why, style: TextStyle(color: Palette.text)),
        ]),
      ),
      subtitle: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
        if (detail.isNotEmpty) EmojiText(detail, store: store, ours: true, style: TextStyle(color: Palette.muted)),
        Text(Pure.whenLabel(e['at'] as int), style: TextStyle(fontSize: 12, color: Palette.muted)),
      ]),
    );
  }
}
