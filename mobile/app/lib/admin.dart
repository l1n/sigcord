// Server management: create and edit the server, channels, categories and
// roles, assign roles, invite, kick, ban and unban, server emoji, nicknames,
// following opt-in channels, ownership and leaving. Changes become manifest
// snapshots in the server's control group; a client with Signal admin powers
// carries out the group membership changes. Each action is offered only to
// those whose permissions allow it (guild-core checks again).

import 'dart:convert';
import 'dart:io';
import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'attachments.dart';
import 'audit.dart';
import 'calls.dart' show isCallChannel;
import 'automod.dart';
import 'commands.dart';
import 'stickers.dart';
import 'discover.dart';
import 'dms.dart';
import 'emoji.dart';
import 'events.dart';
import 'follows.dart';
import 'forum.dart';
import 'image_viewer.dart' show viewAvatar;
import 'in_common.dart';
import 'invites.dart';
import 'messages.dart' show PackImage;
import 'mod_reason.dart';
import 'notify.dart';
import 'onboarding.dart';
import 'overrides.dart';
import 'profiles.dart';
import 'pure.dart';
import 'reports.dart';
import 'templates.dart';
import 'store.dart';
import 'theme.dart';
import 'webhooks.dart';

/// Slowmode choices, as in Discord (seconds; 0 is off).
const slowmodes = [0, 5, 10, 15, 30, 60, 120, 300, 600, 900, 1800, 3600, 7200, 21600];

const _roleColors = [0x5865F2, 0x2ECC71, 0x9B59B6, 0xE91E63, 0xF1C40F, 0xE67E22, 0xE74C3C, 0x1ABC9C, 0x95A5A6];

Future<void> showServerMenu(BuildContext context, GuildStore store) async {
  // Core's answers: what we may do here, and which settings pages we'd see.
  bool can(String what) => store.can(what);
  bool cap(String page) => store.cap(page);
  final owner = store.isOwner;
  void go(BuildContext ctx, void Function() f) {
    Navigator.pop(ctx);
    f();
  }

  await showModalBottomSheet<void>(
    context: context,
    isScrollControlled: true,
    builder: (ctx) => SafeArea(
      child: ConstrainedBox(
        constraints: BoxConstraints(maxHeight: MediaQuery.sizeOf(ctx).height * 0.85),
        child: SingleChildScrollView(
          child: Column(mainAxisSize: MainAxisSize.min, children: [
            Padding(
              padding: const EdgeInsets.all(16),
              child: EmojiText(store.tree?['name'] as String? ?? '',
                  store: store, style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
            ),
            if (can('invite'))
              ListTile(
                  leading: const Icon(Icons.person_add_alt_1_rounded),
                  title: const Text('Invite people'),
                  subtitle: Text(store.tree?['invite_link'] != null ? 'Invite link and contacts' : 'From your contacts, or turn on a link'),
                  onTap: () => go(ctx, () => showInvite(context, store))),
            if (cap('join_requests'))
              ListTile(
                  leading: Badge(
                    isLabelVisible: ((store.tree?['join_requests'] as int?) ?? 0) > 0,
                    label: Text('${store.tree?['join_requests']}'),
                    child: const Icon(Icons.how_to_reg_rounded),
                  ),
                  title: const Text('Join requests'),
                  subtitle: const Text('People asking to join with the link'),
                  onTap: () => go(ctx, () => showJoinRequests(context, store))),
            ReportsTile(store: store, onTap: () => go(ctx, () => showReports(context, store))),
            ListTile(
                leading: const Icon(Icons.event_rounded),
                title: Text(store.upcomingEvents == 1 ? '1 Event' : '${store.upcomingEvents} Events'),
                subtitle: can('manage_events') ? const Text('See and schedule events') : null,
                onTap: () => go(ctx, () => showEvents(context, store))),
            ListTile(
                leading: Icon(store.servers.where((s) => s['id'] == store.serverId).firstOrNull?['muted'] == true
                    ? Icons.notifications_off_outlined
                    : Icons.notifications_none_rounded),
                title: const Text('Mute and notifications'),
                onTap: () => go(ctx, () => showNotifyOptions(context, store, target: store.serverId!, noun: 'server'))),
            if (cap('webhooks') && !cap('overview')) ...[
              ListTile(
                  leading: const Icon(Icons.webhook_rounded),
                  title: const Text('Webhooks'),
                  onTap: () => go(ctx, () => showWebhooks(context, store))),
              ListTile(
                  leading: const Icon(Icons.terminal_rounded),
                  title: const Text('Slash commands'),
                  onTap: () => go(ctx, () => showSlashCommands(context, store))),
            ],
            if (cap('overview'))
              ListTile(
                  leading: const Icon(Icons.settings_rounded),
                  title: const Text('Server settings'),
                  subtitle: const Text('Name, description and icon'),
                  onTap: () => go(ctx, () => showServerSettings(context, store))),
            if (cap('discovery'))
              ListTile(
                  leading: const Icon(Icons.explore_outlined),
                  title: const Text('Discovery'),
                  subtitle: const Text('List the server in directory channels'),
                  onTap: () => go(ctx, () => showDiscoverySettings(context, store))),
            if (cap('audit'))
              ListTile(
                  leading: const Icon(Icons.history_rounded),
                  title: const Text('Audit log'),
                  subtitle: const Text('Who changed what'),
                  onTap: () => go(ctx, () => showAuditLog(context, store))),
            if (cap('automod'))
              ListTile(
                  leading: const Icon(Icons.shield_outlined),
                  title: const Text('AutoMod'),
                  subtitle: const Text('Blocked words'),
                  onTap: () => go(ctx, () => showAutomod(context, store))),
            if (cap('rules'))
              ListTile(
                  leading: const Icon(Icons.rule_rounded),
                  title: const Text('Rules'),
                  subtitle: const Text('What members agree to before posting'),
                  onTap: () => go(ctx, () => showRulesEditor(context, store))),
            if (store.hasOnboarding)
              ListTile(
                  leading: const Icon(Icons.checklist_rounded),
                  title: const Text('Channels & Roles'),
                  subtitle: const Text('Change your answers to the server’s questions'),
                  onTap: () => go(ctx, () => showChannelsAndRoles(context, store))),
            if (!cap('rules') && ((store.tree?['rules'] as List?) ?? []).isNotEmpty)
              ListTile(
                  leading: const Icon(Icons.rule_rounded),
                  title: const Text('Server rules'),
                  onTap: () => go(ctx, () => showRulesSheet(context, store))),
            if (can('manage_channels')) ...[
              ListTile(
                  leading: const Icon(Icons.add_comment_rounded),
                  title: const Text('Create channel'),
                  subtitle: Text(store.caps['group_admin'] == true ? 'Creates a new Signal group' : 'Needs a desktop admin client'),
                  enabled: store.caps['group_admin'] == true,
                  onTap: () => go(ctx, () => showCreateChannel(context, store))),
              ListTile(
                  leading: const Icon(Icons.create_new_folder_rounded),
                  title: const Text('Create category'),
                  onTap: () => go(ctx, () => _createCategory(context, store))),
            ],
            if (cap('roles'))
              ListTile(
                  leading: const Icon(Icons.shield_rounded),
                  title: const Text('Roles'),
                  subtitle: const Text('Create, edit and delete roles'),
                  onTap: () => go(ctx, () => showRoles(context, store))),
            if (cap('emoji'))
              ListTile(
                  leading: const Icon(Icons.add_reaction_rounded),
                  title: const Text('Emoji'),
                  subtitle: const Text('Upload and remove server emoji'),
                  onTap: () => go(ctx, () => showEmojiManager(context, store))),
            if (cap('bans'))
              ListTile(
                  leading: const Icon(Icons.gavel_rounded),
                  title: const Text('Bans'),
                  onTap: () => go(ctx, () => showBans(context, store))),
            ListTile(
                leading: const Icon(Icons.badge_rounded),
                title: const Text('Change nickname'),
                subtitle: const Text('How you appear in this server'),
                onTap: () => go(ctx, () => showNickname(context, store))),
            ListTile(
                leading: const Icon(Icons.sync_rounded),
                title: const Text('Re-sync server settings'),
                onTap: () => go(ctx, () => store.run(() => store.guild.call('request_sync', {'server': store.serverId})))),
            if (owner)
              ListTile(
                  leading: Icon(Icons.workspace_premium_rounded, color: Palette.danger),
                  title: Text('Transfer ownership', style: TextStyle(color: Palette.danger)),
                  onTap: () => go(ctx, () => showTransferOwnership(context, store)))
            else
              ListTile(
                  leading: Icon(Icons.logout_rounded, color: Palette.danger),
                  title: Text('Leave server', style: TextStyle(color: Palette.danger)),
                  onTap: () => go(ctx, () => confirmLeave(context, store))),
          ]),
        ),
      ),
    ),
  );
}

/// Ask before something that's hard to undo.
Future<bool> confirm(BuildContext context, String title, String body, String action, {bool danger = true}) async {
  final ok = await showDialog<bool>(
    context: context,
    builder: (ctx) => AlertDialog(
      title: Text(title),
      content: Text(body, style: TextStyle(color: Palette.muted)),
      actions: [
        TextButton(onPressed: () => Navigator.pop(ctx, false), child: const Text('Cancel')),
        FilledButton(
          style: danger ? FilledButton.styleFrom(backgroundColor: Palette.dangerFill, foregroundColor: Colors.white) : null,
          onPressed: () => Navigator.pop(ctx, true),
          child: Text(action),
        ),
      ],
    ),
  );
  return ok == true;
}

Widget _sheetTitle(String text) => Padding(
      padding: const EdgeInsets.fromLTRB(16, 16, 16, 8),
      child: Text(text, style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
    );

TextStyle get _sectionStyle => TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted);

Future<void> showCreateServer(BuildContext context, GuildStore store) async {
  final name = TextEditingController();
  final icon = TextEditingController(text: '✨');
  final ok = await showDialog<bool>(
    context: context,
    builder: (ctx) => AlertDialog(
      title: const Text('Create a server'),
      content: Column(mainAxisSize: MainAxisSize.min, children: [
        Text('A server is a hidden sync group plus one Signal group per channel.', style: TextStyle(color: Palette.muted)),
        const SizedBox(height: 12),
        TextField(controller: name, autofocus: true, decoration: const InputDecoration(labelText: 'Server name')),
        const SizedBox(height: 8),
        EmojiField(controller: icon, store: store, label: 'Icon emoji'),
      ]),
      actions: [
        TextButton(onPressed: () => Navigator.pop(ctx, false), child: const Text('Cancel')),
        FilledButton(onPressed: () => Navigator.pop(ctx, true), child: const Text('Create')),
      ],
    ),
  );
  if (ok != true || name.text.trim().isEmpty) return;
  await store.run(() async {
    final id =
        await store.guild.call('create_server', {'name': name.text.trim(), 'icon': icon.text.trim().isEmpty ? null : icon.text.trim()});
    await store.selectServer(id as String, openFirst: true);
  });
}

Future<void> _createCategory(BuildContext context, GuildStore store) async {
  final name = TextEditingController();
  final ok = await showDialog<bool>(
    context: context,
    builder: (ctx) => AlertDialog(
      title: const Text('Create category'),
      content: TextField(controller: name, autofocus: true, decoration: const InputDecoration(labelText: 'Name')),
      actions: [
        TextButton(onPressed: () => Navigator.pop(ctx, false), child: const Text('Cancel')),
        FilledButton(onPressed: () => Navigator.pop(ctx, true), child: const Text('Create')),
      ],
    ),
  );
  if (ok != true || name.text.trim().isEmpty) return;
  await store.run(() => store.guild.call('create_category', {'server': store.serverId, 'name': name.text.trim()}));
}

/// A category's sheet (long-press it, needs manage_channels): rename it, or
/// delete it. Its channels stay, as in Discord, among the uncategorised.
Future<void> showCategorySheet(BuildContext context, GuildStore store, Json cat) async {
  final id = cat['id'] as String?;
  if (id == null || !store.can('manage_channels')) return;
  final pick = await showModalBottomSheet<String>(
    context: context,
    builder: (ctx) => SafeArea(
      child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        Padding(
          padding: const EdgeInsets.all(16),
          child: EmojiText((cat['name'] as String? ?? '').toUpperCase(),
              store: store, style: TextStyle(fontSize: 16, fontWeight: FontWeight.w800, color: Palette.header)),
        ),
        ListTile(
            leading: const Icon(Icons.add_comment_rounded),
            title: const Text('Create channel'),
            enabled: store.caps['group_admin'] == true,
            onTap: () => Navigator.pop(ctx, 'channel')),
        ListTile(leading: const Icon(Icons.edit_rounded), title: const Text('Rename category'), onTap: () => Navigator.pop(ctx, 'rename')),
        ListTile(
            leading: Icon(Icons.delete_rounded, color: Palette.danger),
            title: Text('Delete category', style: TextStyle(color: Palette.danger)),
            onTap: () => Navigator.pop(ctx, 'delete')),
      ]),
    ),
  );
  if (pick == null || !context.mounted) return;
  switch (pick) {
    case 'channel':
      await showCreateChannel(context, store, category: id);
    case 'rename':
      final name = TextEditingController(text: cat['name'] as String? ?? '');
      final ok = await showDialog<bool>(
        context: context,
        builder: (ctx) => AlertDialog(
          title: const Text('Rename category'),
          content: TextField(controller: name, autofocus: true, decoration: const InputDecoration(labelText: 'Name')),
          actions: [
            TextButton(onPressed: () => Navigator.pop(ctx, false), child: const Text('Cancel')),
            FilledButton(onPressed: () => Navigator.pop(ctx, true), child: const Text('Save')),
          ],
        ),
      );
      if (ok != true || name.text.trim().isEmpty || name.text.trim() == cat['name']) return;
      await store.renameCategory(id, name.text.trim());
    case 'delete':
      final n = ((cat['channels'] as List?) ?? []).length;
      if (!await confirmAsk(context, store, Pure.deleteCategoryConfirm(cat['name'] as String? ?? '', n))) return;
      await store.deleteCategory(id);
  }
}

List<Map<String, dynamic>> _roles(GuildStore store) => ((store.members?['roles'] as List?) ?? []).cast<Map<String, dynamic>>();

Future<void> showCreateChannel(BuildContext context, GuildStore store, {String? category, String kind = 'text'}) =>
    showChannelEditor(context, store, category: category, kind: kind);

/// The channel kinds the editor offers. Others (from a newer app) show as
/// they are and are left alone on save.
const channelKinds = ['text', 'announcement', 'voice', 'stage'];

/// Create a channel, or with [channel] edit it.
Future<void> showChannelEditor(BuildContext context, GuildStore store, {Json? channel, String? category, String kind = 'text'}) async {
  final cats = ((store.tree?['categories'] as List?) ?? []).cast<Map<String, dynamic>>().where((c) => c['id'] != null).toList();
  final editing = channel != null;
  Json? current;
  if (editing) {
    try {
      current = await store.guild.call('channel_settings', {'server': store.serverId, 'channel': channel['id']}) as Json;
    } catch (e) {
      store.showNotice('$e');
      return;
    }
  }
  final name = TextEditingController(text: current?['name'] as String? ?? '');
  final topic = TextEditingController(text: current?['topic'] as String? ?? '');
  // Core's pick: a new voice channel under a Voice category if there is
  // one, else the first category.
  String? cat = editing
      ? current!['category'] as String?
      : category ?? Pure.defaultCategory([for (final c in cats) {'id': c['id'], 'name': c['name'] ?? ''}], kind);
  if (cat != null && !cats.any((c) => c['id'] == cat)) cat = null;
  final wasKind = current?['kind'] as String? ?? kind;
  kind = wasKind;
  final picked = <String>{...((current?['roles'] as List?) ?? const []).cast<String>()};
  var private = picked.isNotEmpty;
  var optIn = current?['opt_in'] == true;
  var slowmode = (current?['slowmode'] as int?) ?? 0;
  var forum = current?['forum'] == true;
  var media = current?['media'] == true;
  var ageRestricted = current?['age_restricted'] == true;
  final wasDirectory = current?['directory'] == true;
  var directory = wasDirectory;
  var tags = ((current?['tags'] as List?) ?? const []).cast<String>().toList();
  // One set elsewhere (a bot, a template, the desktop) stays a choice, so
  // saving another change keeps it.
  final slowChoices = {...slowmodes, slowmode}.toList()..sort();
  final roles = _roles(store);
  if (!context.mounted) return;
  final ok = await showDialog<bool>(
    context: context,
    builder: (ctx) => StatefulBuilder(
      builder: (ctx, set) => AlertDialog(
        title: Text(editing ? 'Edit channel' : 'Create channel'),
        content: SingleChildScrollView(
          child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
            TextField(
                controller: name,
                autofocus: !editing,
                decoration: InputDecoration(labelText: 'Channel name', prefixText: isCallChannel(kind) ? null : '# ')),
            if (editing) ...[
              const SizedBox(height: 8),
              TextField(controller: topic, maxLines: 3, minLines: 1, decoration: const InputDecoration(labelText: 'Topic')),
            ],
            const SizedBox(height: 10),
            if (cats.isNotEmpty)
              DropdownButtonFormField<String?>(
                initialValue: cat,
                decoration: const InputDecoration(labelText: 'Category'),
                items: [
                  const DropdownMenuItem(value: null, child: Text('No category')),
                  for (final c in cats) DropdownMenuItem(value: c['id'] as String, child: EmojiText(c['name'] as String, store: store)),
                ],
                onChanged: (v) => set(() => cat = v),
              ),
            const SizedBox(height: 8),
            SegmentedButton<String>(
              showSelectedIcon: false,
              style: const ButtonStyle(
                  visualDensity: VisualDensity.compact, padding: WidgetStatePropertyAll(EdgeInsets.symmetric(horizontal: 4))),
              segments: [
                // Labels only, shrunk to fit: with icons they don't fit a
                // phone's dialog.
                for (final (k, l) in [('text', 'Text'), ('announcement', 'Announce'), ('voice', 'Voice'), ('stage', 'Stage')])
                  ButtonSegment(value: k, label: FittedBox(fit: BoxFit.scaleDown, child: Text(l, maxLines: 1, softWrap: false))),
                if (!channelKinds.contains(wasKind)) ButtonSegment(value: wasKind, label: Text(wasKind)),
              ],
              selected: {kind},
              onSelectionChanged: (s) => set(() {
                kind = s.first;
                if (isCallChannel(kind)) {
                  forum = false;
                  media = false;
                }
              }),
            ),
            if (isCallChannel(kind))
              Padding(
                padding: const EdgeInsets.only(top: 8),
                child: Text(
                  kind == 'stage'
                      ? 'A voice channel where only speakers talk: moderators invite people up, everyone else listens. It has a chat too.'
                      : 'Members join its call, from the phone or the desktop app. It has a chat too.',
                  style: TextStyle(color: Palette.muted, fontSize: 12.5),
                ),
              ),
            if (editing) ...[
              const SizedBox(height: 10),
              DropdownButtonFormField<int>(
                initialValue: slowmode,
                decoration: const InputDecoration(
                  labelText: 'Slowmode',
                  helperText: 'How long members wait between messages',
                ),
                items: [for (final s in slowChoices) DropdownMenuItem(value: s, child: Text(s == 0 ? 'Off' : Pure.shortDuration(s)))],
                onChanged: (v) => set(() => slowmode = v ?? 0),
              ),
              SwitchListTile(
                contentPadding: EdgeInsets.zero,
                title: const Text('Directory channel'),
                subtitle: const Text('Invite links posted here show in members’ Discover'),
                value: directory,
                onChanged: (v) => set(() => directory = v),
              ),
            ],
            if (!isCallChannel(kind)) ...[
              SwitchListTile(
                contentPadding: EdgeInsets.zero,
                title: const Text('Forum'),
                subtitle: const Text('Posts with titles and tags instead of a chat'),
                value: forum,
                onChanged: (v) => set(() {
                  forum = v;
                  if (!v) media = false;
                }),
              ),
              SwitchListTile(
                contentPadding: EdgeInsets.zero,
                title: const Text('Media channel'),
                subtitle: const Text('A gallery: every post is an image or video'),
                value: media,
                onChanged: (v) => set(() {
                  media = v;
                  if (v) forum = true;
                }),
              ),
              if (forum) TagEditor(store: store, tags: tags, onChanged: (t) => set(() => tags = t)),
            ],
            SwitchListTile(
              contentPadding: EdgeInsets.zero,
              title: const Text('Age-restricted'),
              subtitle: const Text('Members say they’re 18 or older before it shows'),
              value: ageRestricted,
              onChanged: (v) => set(() => ageRestricted = v),
            ),
            SwitchListTile(
              contentPadding: EdgeInsets.zero,
              title: const Text('Opt-in'),
              subtitle: const Text('Only people who follow it are added to its Signal group'),
              value: optIn,
              onChanged: (v) => set(() => optIn = v),
            ),
            SwitchListTile(
              contentPadding: EdgeInsets.zero,
              title: const Text('Private channel'),
              subtitle: const Text('Only these roles are added to its Signal group'),
              value: private,
              onChanged: (v) => set(() => private = v),
            ),
            if (private)
              Wrap(spacing: 6, children: [
                for (final r in roles)
                  FilterChip(
                    label: roleLabel(store, r),
                    selected: picked.contains(r['id']),
                    selectedColor: roleColor(r['color'])?.withValues(alpha: 0.35),
                    onSelected: (v) => set(() => v ? picked.add(r['id'] as String) : picked.remove(r['id'])),
                  ),
              ]),
          ]),
        ),
        actions: [
          TextButton(onPressed: () => Navigator.pop(ctx, false), child: const Text('Cancel')),
          FilledButton(onPressed: () => Navigator.pop(ctx, true), child: Text(editing ? 'Save' : 'Create')),
        ],
      ),
    ),
  );
  if (ok != true || name.text.trim().isEmpty) return;
  final visible = private ? picked.toList() : <String>[];
  if (!editing) {
    await store.run(() => store.guild.call('create_channel', {
          'server': store.serverId,
          'name': name.text.trim(),
          'category': cat,
          'kind': channelKinds.contains(kind) ? kind : 'text',
          'roles': visible,
          'opt_in': optIn,
          'forum': forum,
          'media': media,
          'tags': tags,
          'age_restricted': ageRestricted,
        }));
    return;
  }
  await store.run(() => store.guild.call('edit_channel', {
        'server': store.serverId,
        'channel': channel['id'],
        'name': name.text.trim(),
        'topic': topic.text.trim(),
        if (kind != wasKind) 'kind': kind,
        'roles': visible,
        'opt_in': optIn,
        'category': cat ?? '',
        'slowmode': slowmode,
        'forum': forum,
        'media': media,
        if (forum) 'tags': tags,
        'age_restricted': ageRestricted,
      }));
  if (directory != wasDirectory) {
    await store.run(() async {
      await store.guild.call('set_directory', {'server': store.serverId, 'channel': channel['id'], 'on': directory});
      store.showNotice(directory
          ? '#${name.text.trim()} is a directory: links posted there show in Discover.'
          : '#${name.text.trim()} isn’t a directory any more.');
    });
  }
}

/// What can be done with a channel: follow or unfollow it (opt-in channels),
/// edit or delete it (manage_channels).
Future<void> showChannelSheet(BuildContext context, GuildStore store, Json ch) async {
  final manage = store.can('manage_channels');
  final optIn = ch['opt_in'] == true;
  final following = ch['following'] == true;
  final joined = ch['joined'] == true;
  final tags = [
    if (ch['kind'] == 'announcement') 'Announcement',
    if (ch['kind'] == 'voice') 'Voice channel',
    if (ch['kind'] == 'stage') 'Stage',
    if (ch['locked'] == true) 'Private',
    if (optIn) 'Opt-in',
    if (optIn && following && !joined) 'Waiting to be added',
    if (!optIn && !joined) 'Not in its Signal group yet',
  ];
  await showModalBottomSheet<void>(
    context: context,
    builder: (ctx) => SafeArea(
      child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 16, 16, 8),
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
            EmojiText('${isCallChannel(ch['kind'] as String?) ? '' : '#'}${ch['name']}',
                store: store, style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
            if ((ch['topic'] as String? ?? '').isNotEmpty)
              Padding(
                padding: const EdgeInsets.only(top: 2),
                child: EmojiText(ch['topic'] as String, store: store, style: TextStyle(color: Palette.muted)),
              ),
            if (tags.isNotEmpty)
              Padding(
                padding: const EdgeInsets.only(top: 8),
                child: Wrap(spacing: 6, runSpacing: 4, children: [
                  for (final t in tags)
                    Container(
                      padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 2),
                      decoration: BoxDecoration(color: Palette.rail, borderRadius: BorderRadius.circular(10)),
                      child: Text(t, style: TextStyle(fontSize: 12, color: Palette.muted)),
                    ),
                ]),
              ),
          ]),
        ),
        // As a chat's menu: Mark as read where there's something to read,
        // and a timer we can't change here, with what would let us.
        if (ch['can_mark_read'] == true) markReadTile(context, ctx, store, ch),
        if (ch['timer_note'] is String) timerNoteTile(ch),
        ListTile(
          leading: Icon(ch['muted'] == true ? Icons.notifications_off_outlined : Icons.notifications_none_rounded),
          title: Text(ch['muted'] == true ? 'Muted' : 'Mute and notifications'),
          onTap: () {
            Navigator.pop(ctx);
            showNotifyOptions(context, store, target: ch['group'] as String, noun: 'channel', inherit: 'Use server default');
          },
        ),
        if (optIn && !following)
          ListTile(
            leading: const Icon(Icons.add_circle_outline_rounded),
            title: const Text('Follow'),
            subtitle: const Text('An admin’s device adds you to its Signal group'),
            onTap: () {
              Navigator.pop(ctx);
              store.follow(ch, true);
            },
          ),
        if (ch['kind'] == 'announcement' && store.channel?['group'] == ch['group'] && store.followTargets.isNotEmpty)
          ListTile(
            leading: const Icon(Icons.campaign_outlined),
            title: const Text('Follow into another server'),
            subtitle: const Text('Its new posts show up in a channel there'),
            onTap: () {
              Navigator.pop(ctx);
              showFollowPicker(context, store);
            },
          ),
        if (optIn && following)
          ListTile(
            leading: const Icon(Icons.remove_circle_outline_rounded),
            title: const Text('Unfollow'),
            subtitle: const Text('Leave its Signal group'),
            onTap: () {
              Navigator.pop(ctx);
              confirmUnfollow(context, store, ch);
            },
          ),
        if (manage) ...[
          ListTile(
            leading: const Icon(Icons.edit_rounded),
            title: const Text('Edit channel'),
            onTap: () {
              Navigator.pop(ctx);
              showChannelEditor(context, store, channel: ch);
            },
          ),
          ListTile(
            leading: const Icon(Icons.admin_panel_settings_outlined),
            title: const Text('Permissions'),
            subtitle: const Text('Who may post and react here'),
            onTap: () {
              Navigator.pop(ctx);
              showChannelPermissions(context, store, ch);
            },
          ),
          ListTile(
            leading: Icon(Icons.delete_outline_rounded, color: Palette.danger),
            title: Text('Delete channel', style: TextStyle(color: Palette.danger)),
            onTap: () async {
              Navigator.pop(ctx);
              if (await confirmAsk(context, store, Pure.deleteChannelConfirm(ch['name'] as String? ?? ''))) {
                await store.deleteChannel(ch);
              }
            },
          ),
        ],
        if (!optIn && !manage)
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 4, 16, 16),
            child: Text('Your roles decide which channels you are in.', style: TextStyle(color: Palette.muted)),
          ),
        const SizedBox(height: 8),
      ]),
    ),
  );
}

Future<void> confirmUnfollow(BuildContext context, GuildStore store, Json ch) async {
  if (await confirm(
      context, 'Unfollow #${ch['name']}?', 'You’ll be removed from its Signal group. You can follow it again any time.', 'Unfollow',
      danger: false)) {
    await store.follow(ch, false);
  }
}

Future<void> showCreateRole(BuildContext context, GuildStore store) => showRoleEditor(context, store);

/// The roles list: tap one to edit it. Roles at or above your own top role
/// can't be changed (the owner can change all of them): the role view's `editable`.
Future<void> showRoles(BuildContext context, GuildStore store) async {
  await showModalBottomSheet<void>(
    context: context,
    isScrollControlled: true,
    builder: (ctx) => ListenableBuilder(
      listenable: store,
      builder: (ctx, _) {
        final roles = _roles(store);
        return SafeArea(
          child: ConstrainedBox(
            constraints: BoxConstraints(maxHeight: MediaQuery.sizeOf(ctx).height * 0.8),
            child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
              Row(children: [
                Expanded(child: _sheetTitle('Roles')),
                Padding(
                  padding: const EdgeInsets.only(right: 12, top: 8),
                  child: FilledButton.icon(
                    onPressed: () => showRoleEditor(context, store),
                    icon: const Icon(Icons.add, size: 18),
                    label: const Text('Create'),
                  ),
                ),
              ]),
              if (roles.isEmpty)
                Padding(padding: const EdgeInsets.all(24), child: Text('No roles yet.', style: TextStyle(color: Palette.muted))),
              Flexible(
                child: ListView(shrinkWrap: true, children: [
                  for (final r in roles)
                    Builder(builder: (_) {
                      final editable = r['editable'] == true;
                      final members = r['members'] as int? ?? 0;
                      return ListTile(
                        enabled: editable,
                        leading: CircleAvatar(radius: 10, backgroundColor: roleColor(r['color'])),
                        title: roleLabel(store, r),
                        subtitle: Text(
                            [
                              '$members ${members == 1 ? 'member' : 'members'}',
                              if (!editable) 'above your highest role',
                            ].join(' · '),
                            style: TextStyle(color: Palette.muted)),
                        trailing: editable ? const Icon(Icons.chevron_right_rounded) : const Icon(Icons.lock_outline_rounded, size: 18),
                        onTap: () => showRoleEditor(context, store, role: r),
                      );
                    }),
                ]),
              ),
              const SizedBox(height: 8),
            ]),
          ),
        );
      },
    ),
  );
}

/// Create a role, or with [role] edit (or delete) it.
Future<void> showRoleEditor(BuildContext context, GuildStore store, {Json? role}) async {
  final editing = role != null;
  // Core's editor: every permission in its words, ticked as the role has
  // them (a new role: @everyone's defaults we may give), and which we may
  // change (only what we hold ourselves); for a role, what deleting it does.
  final Json editor;
  try {
    editor = await store.guild.call('role_editor', {'server': store.serverId, if (editing) 'role': role['id']}) as Json;
  } catch (e) {
    store.showNotice('$e');
    return;
  }
  final choices = ((editor['permissions'] as List?) ?? const []).cast<Json>();
  final name = TextEditingController(text: role?['name'] as String? ?? '');
  final emoji = TextEditingController(text: role?['emoji'] as String? ?? '');
  var color = (role?['color'] as int?) ?? _roleColors.first;
  final colors = [if (!_roleColors.contains(color)) color, ..._roleColors];
  var hoist = role == null ? true : role['hoist'] == true;
  var mentionable = role?['mentionable'] == true;
  final perms = <String>{for (final c in choices) if (c['on'] == true) c['key'] as String};
  if (!context.mounted) return;
  final result = await showDialog<String>(
    context: context,
    builder: (ctx) => StatefulBuilder(
      builder: (ctx, set) => AlertDialog(
        title: Text(editing ? 'Edit role' : 'Create role'),
        content: SingleChildScrollView(
          child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
            TextField(controller: name, autofocus: !editing, decoration: const InputDecoration(labelText: 'Role name')),
            const SizedBox(height: 8),
            EmojiField(controller: emoji, store: store, label: 'Badge emoji (optional)'),
            const SizedBox(height: 12),
            Wrap(spacing: 8, runSpacing: 8, children: [
              for (final c in colors)
                InkWell(
                  onTap: () => set(() => color = c),
                  child: CircleAvatar(
                    radius: 14,
                    backgroundColor: Color(0xFF000000 | c),
                    child: c == color ? const Icon(Icons.check, size: 16, color: Colors.white) : null,
                  ),
                ),
            ]),
            SwitchListTile(
              contentPadding: EdgeInsets.zero,
              title: const Text('Show separately in member list'),
              value: hoist,
              onChanged: (v) => set(() => hoist = v),
            ),
            SwitchListTile(
              contentPadding: EdgeInsets.zero,
              title: const Text('Allow anyone to @mention this role'),
              subtitle: const Text('People with Mention @everyone always can'),
              value: mentionable,
              onChanged: (v) => set(() => mentionable = v),
            ),
            Text('PERMISSIONS', style: _sectionStyle),
            const SizedBox(height: 6),
            Wrap(spacing: 6, runSpacing: 4, children: [
              for (final c in choices)
                FilterChip(
                  label: Text(c['label'] as String),
                  selected: perms.contains(c['key']),
                  onSelected: c['can_change'] == true ? (v) => set(() => v ? perms.add(c['key'] as String) : perms.remove(c['key'])) : null,
                ),
            ]),
          ]),
        ),
        actions: [
          if (editing)
            TextButton(
              style: TextButton.styleFrom(foregroundColor: Palette.danger),
              onPressed: () => Navigator.pop(ctx, 'delete'),
              child: const Text('Delete'),
            ),
          TextButton(onPressed: () => Navigator.pop(ctx), child: const Text('Cancel')),
          FilledButton(onPressed: () => Navigator.pop(ctx, 'save'), child: Text(editing ? 'Save' : 'Create')),
        ],
      ),
    ),
  );
  if (result == 'delete' && role != null) {
    if (!context.mounted) return;
    // Delete's question comes with the role editor, from core.
    final ask = (editor['delete'] as Json?)?['confirm'] as Json?;
    if (ask != null && await confirmAsk(context, store, ask)) {
      await store.run(() => store.guild.call('delete_role', {'server': store.serverId, 'role': role['id']}));
    }
    return;
  }
  if (result != 'save' || name.text.trim().isEmpty) return;
  if (!editing) {
    await store.run(() => store.guild.call('create_role', {
          'server': store.serverId,
          'name': name.text.trim(),
          'color': color,
          'permissions': perms.toList(),
          'hoist': hoist,
          'emoji': emoji.text.trim().isEmpty ? null : emoji.text.trim(),
          'mentionable': mentionable,
        }));
    return;
  }
  await store.run(() => store.guild.call('edit_role', {
        'server': store.serverId,
        'role': role['id'],
        'name': name.text.trim(),
        'color': color,
        'emoji': emoji.text.trim(),
        'permissions': perms.toList(),
        'hoist': hoist,
        'mentionable': mentionable,
      }));
}

// ------------------------------------------------------------ server settings

Future<void> showServerSettings(BuildContext context, GuildStore store) async {
  Json st;
  try {
    st = await store.serverSettings();
  } catch (e) {
    store.showNotice('$e');
    return;
  }
  final name = TextEditingController(text: st['name'] as String? ?? '');
  final description = TextEditingController(text: st['description'] as String? ?? '');
  final icon = TextEditingController(text: st['icon_emoji'] as String? ?? '');
  if (!context.mounted) return;
  final ok = await showDialog<bool>(
    context: context,
    builder: (ctx) => AlertDialog(
      title: const Text('Server settings'),
      content: SingleChildScrollView(
        child: Column(mainAxisSize: MainAxisSize.min, children: [
          TextField(controller: name, decoration: const InputDecoration(labelText: 'Server name')),
          const SizedBox(height: 8),
          TextField(controller: description, minLines: 2, maxLines: 5, decoration: const InputDecoration(labelText: 'Description')),
          const SizedBox(height: 8),
          EmojiField(controller: icon, store: store, label: 'Icon emoji', helper: 'Empty shows the server’s initials'),
          const SizedBox(height: 12),
          if (store.cap('audit'))
            ListTile(
              contentPadding: EdgeInsets.zero,
              leading: const Icon(Icons.history_rounded),
              title: const Text('Audit log'),
              subtitle: const Text('Who changed what in this server'),
              trailing: const Icon(Icons.chevron_right),
              onTap: () => showAuditLog(ctx, store),
            ),
          if (store.cap('automod'))
            ListTile(
              contentPadding: EdgeInsets.zero,
              leading: const Icon(Icons.shield_outlined),
              title: const Text('AutoMod'),
              subtitle: const Text('Blocked words'),
              trailing: const Icon(Icons.chevron_right),
              onTap: () => showAutomod(ctx, store),
            ),
          if (store.cap('rules'))
            ListTile(
              contentPadding: EdgeInsets.zero,
              leading: const Icon(Icons.rule_rounded),
              title: const Text('Rules'),
              subtitle: const Text('Screening for new members'),
              trailing: const Icon(Icons.chevron_right),
              onTap: () => showRulesEditor(ctx, store),
            ),
          if (store.cap('onboarding'))
            ListTile(
                contentPadding: EdgeInsets.zero,
                leading: const Icon(Icons.checklist_rounded),
                title: const Text('Onboarding'),
                subtitle: Text(store.hasOnboarding
                    ? '${(store.onboarding!['questions'] as List).length} questions for new members'
                    : 'Questions that give roles and channels'),
                trailing: const Icon(Icons.chevron_right),
                onTap: () => showOnboardingSettings(ctx, store),
              ),
          if (store.cap('template'))
            ListTile(
              contentPadding: EdgeInsets.zero,
              leading: const Icon(Icons.copy_all_rounded),
              title: const Text('Template'),
              subtitle: const Text('Share this server’s layout'),
              trailing: const Icon(Icons.chevron_right),
              onTap: () => showTemplate(ctx, store),
            ),
          if (store.cap('invites'))
            ListTile(
              contentPadding: EdgeInsets.zero,
              leading: const Icon(Icons.link_rounded),
              title: const Text('Invite link'),
              subtitle: Text(inviteModeLine(store.tree)),
              trailing: const Icon(Icons.chevron_right),
              onTap: () => showInvite(ctx, store),
            ),
          if (store.cap('join_requests'))
            ListTile(
              contentPadding: EdgeInsets.zero,
              leading: const Icon(Icons.how_to_reg_rounded),
              title: const Text('Join requests'),
              subtitle: Text('${store.tree?['join_requests'] ?? 0} waiting'),
              trailing: const Icon(Icons.chevron_right),
              onTap: () => showJoinRequests(ctx, store),
            ),
          if (store.cap('webhooks'))
            ListTile(
              contentPadding: EdgeInsets.zero,
              leading: const Icon(Icons.webhook_rounded),
              title: const Text('Webhooks'),
              subtitle: const Text('Let other services post in a channel'),
              trailing: const Icon(Icons.chevron_right),
              onTap: () => showWebhooks(ctx, store),
            ),
          ListTile(
            contentPadding: EdgeInsets.zero,
            leading: const Icon(Icons.terminal_rounded),
            title: const Text('Slash commands'),
            subtitle: const Text('What bots here answer, by bot'),
            trailing: const Icon(Icons.chevron_right),
            onTap: () => showSlashCommands(ctx, store),
          ),
          if (store.cap('follows'))
            ListTile(
              contentPadding: EdgeInsets.zero,
              leading: const Icon(Icons.campaign_outlined),
              title: const Text('Channel follows'),
              subtitle: const Text('Announcements followed into this server'),
              trailing: const Icon(Icons.chevron_right),
              onTap: () => showChannelFollows(ctx, store),
            ),
        ]),
      ),
      actions: [
        TextButton(onPressed: () => Navigator.pop(ctx, false), child: const Text('Cancel')),
        FilledButton(onPressed: () => Navigator.pop(ctx, true), child: const Text('Save')),
      ],
    ),
  );
  if (ok != true) return;
  if (name.text.trim().isEmpty) {
    store.showNotice('A server needs a name.');
    return;
  }
  final changes = <String, dynamic>{
    if (name.text.trim() != st['name']) 'name': name.text.trim(),
    if (description.text.trim() != (st['description'] ?? '')) 'description': description.text.trim(),
    if (icon.text.trim() != (st['icon_emoji'] ?? '')) 'icon': icon.text.trim(),
  };
  if (changes.isEmpty) return;
  await store.run(() => store.guild.call('edit_server', {'server': store.serverId, ...changes}));
}

Future<void> showNickname(BuildContext context, GuildStore store) async {
  String? current;
  try {
    current = (await store.serverSettings())['nickname'] as String?;
  } catch (e) {
    store.showNotice('$e');
    return;
  }
  final nick = TextEditingController(text: current ?? '');
  if (!context.mounted) return;
  final result = await showDialog<String>(
    context: context,
    builder: (ctx) => AlertDialog(
      title: const Text('Change nickname'),
      content: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
        EmojiText('Only in ${store.tree?['name'] ?? 'this server'}. Everyone else keeps seeing your Signal name elsewhere.',
            store: store, style: TextStyle(color: Palette.muted)),
        const SizedBox(height: 12),
        TextField(controller: nick, autofocus: true, maxLength: 32, decoration: const InputDecoration(labelText: 'Nickname')),
      ]),
      actions: [
        if (current != null) TextButton(onPressed: () => Navigator.pop(ctx, 'reset'), child: const Text('Reset')),
        TextButton(onPressed: () => Navigator.pop(ctx), child: const Text('Cancel')),
        FilledButton(onPressed: () => Navigator.pop(ctx, 'save'), child: const Text('Save')),
      ],
    ),
  );
  if (result == null) return;
  final value = result == 'reset' || nick.text.trim().isEmpty ? null : nick.text.trim();
  if (value == current) return;
  await store.run(() => store.guild.call('set_nickname', {'server': store.serverId, 'nickname': value}));
}

Future<void> showBans(BuildContext context, GuildStore store) async {
  await showModalBottomSheet<void>(
    context: context,
    isScrollControlled: true,
    builder: (ctx) => _BansSheet(store: store),
  );
}

class _BansSheet extends StatefulWidget {
  const _BansSheet({required this.store});
  final GuildStore store;
  @override
  State<_BansSheet> createState() => _BansSheetState();
}

class _BansSheetState extends State<_BansSheet> {
  late Future<Json> settings = widget.store.serverSettings();
  final Set<String> busy = {};

  @override
  Widget build(BuildContext context) {
    final store = widget.store;
    return SafeArea(
      child: ConstrainedBox(
        constraints: BoxConstraints(maxHeight: MediaQuery.sizeOf(context).height * 0.8),
        child: FutureBuilder<Json>(
          future: settings,
          builder: (context, snap) {
            final bans = ((snap.data?['bans'] as List?) ?? const []).cast<Json>();
            return Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
              _sheetTitle('Bans'),
              if (snap.connectionState != ConnectionState.done)
                const Padding(padding: EdgeInsets.all(24), child: Center(child: CircularProgressIndicator()))
              else if (snap.hasError)
                Padding(padding: const EdgeInsets.all(24), child: Text('${snap.error}', style: TextStyle(color: Palette.danger)))
              else if (bans.isEmpty)
                Padding(
                  padding: const EdgeInsets.fromLTRB(16, 8, 16, 24),
                  child: Text('Nobody is banned. Banned people are kept out of every channel’s Signal group.',
                      style: TextStyle(color: Palette.muted)),
                ),
              Flexible(
                child: ListView(shrinkWrap: true, children: [
                  for (final b in bans)
                    ListTile(
                      leading: CircleAvatar(
                        backgroundColor: avatarColor(b['aci'] as String),
                        child: EmojiText(initialOf(b['name'] as String?),
                            store: store, style: const TextStyle(color: Colors.white, fontWeight: FontWeight.w700)),
                      ),
                      title: EmojiText(b['name'] as String? ?? '', store: store),
                      trailing: OutlinedButton(
                        onPressed: busy.contains(b['aci'])
                            ? null
                            : () async {
                                final aci = b['aci'] as String;
                                if (!await confirm(context, 'Unban ${b['name']}?', 'They can be invited back to the server again.', 'Unban',
                                    danger: false)) {
                                  return;
                                }
                                setState(() => busy.add(aci));
                                await store.run(() => store.guild.call('unban', {'server': store.serverId, 'member': aci}));
                                if (mounted) {
                                  setState(() {
                                    busy.remove(aci);
                                    settings = store.serverSettings();
                                  });
                                }
                              },
                        child: busy.contains(b['aci'])
                            ? const SizedBox.square(dimension: 16, child: CircularProgressIndicator(strokeWidth: 2))
                            : const Text('Unban'),
                      ),
                    ),
                ]),
              ),
              const SizedBox(height: 8),
            ]);
          },
        ),
      ),
    );
  }
}

// ------------------------------------------------------------------- emoji

Future<void> showEmojiManager(BuildContext context, GuildStore store) async {
  final canUpload = store.caps['sticker_upload'] == true;
  await showModalBottomSheet<void>(
    context: context,
    isScrollControlled: true,
    builder: (ctx) => ListenableBuilder(
      listenable: store,
      builder: (ctx, _) => SafeArea(
        child: ConstrainedBox(
          constraints: BoxConstraints(maxHeight: MediaQuery.sizeOf(ctx).height * 0.8),
          child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
            Row(children: [
              Expanded(child: _sheetTitle('Emoji — ${store.emoji.length}')),
              Padding(
                padding: const EdgeInsets.only(right: 12, top: 8),
                child: Tooltip(
                  message: canUpload ? 'Uploads a Signal sticker pack' : 'This account can’t upload sticker packs',
                  child: FilledButton.icon(
                    onPressed: canUpload ? () => uploadEmoji(context, store) : null,
                    icon: const Icon(Icons.upload_rounded, size: 18),
                    label: const Text('Upload'),
                  ),
                ),
              ),
            ]),
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 0, 16, 8),
              child: Text('Official Signal apps show each one’s fallback emoji instead.', style: TextStyle(color: Palette.muted)),
            ),
            if (store.emoji.isEmpty)
              Padding(padding: const EdgeInsets.all(24), child: Text('No server emoji yet.', style: TextStyle(color: Palette.muted))),
            Flexible(
              child: ListView(shrinkWrap: true, children: [
                for (final e in store.emoji)
                  ListTile(
                    leading: PackImage.segment(store, e, 36),
                    title: Text(':${e['name']}:'),
                    subtitle: Row(children: [
                      if (store.animatedEmoji.contains(e['name']))
                        Container(
                          margin: const EdgeInsets.only(right: 6),
                          padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 1),
                          decoration: BoxDecoration(color: Palette.rail, borderRadius: BorderRadius.circular(4)),
                          child: Text('ANIMATED', style: TextStyle(fontSize: 10, fontWeight: FontWeight.w700, color: Palette.muted)),
                        ),
                      Text('Fallback ', style: TextStyle(color: Palette.muted)),
                      EmojiGlyph(e['fallback'] as String? ?? '', store: store, size: 16),
                    ]),
                    trailing: IconButton(
                      tooltip: 'Remove :${e['name']}:',
                      icon: Icon(Icons.delete_outline_rounded, color: Palette.danger),
                      onPressed: () async {
                        if (await confirmAsk(ctx, store, Pure.removeEmojiConfirm(e['name'] as String? ?? ''))) {
                          await store.run(() => store.guild.call('remove_emoji', {'server': store.serverId, 'name': e['name']}));
                        }
                      },
                    ),
                  ),
                StickerPacksSection(store: store),
              ]),
            ),
            const SizedBox(height: 8),
          ]),
        ),
      ),
    ),
  );
}

/// Emoji images are uploaded as 128 px square PNGs, whatever was picked
/// (Signal stickers must be PNG/WebP and under 300 KB).
Future<Uint8List> emojiPng(Uint8List bytes, {int size = 128}) async {
  final buffer = await ui.ImmutableBuffer.fromUint8List(bytes);
  final desc = await ui.ImageDescriptor.encoded(buffer);
  final scale = math.min(1.0, size / math.max(desc.width, desc.height));
  final codec = await desc.instantiateCodec(
      targetWidth: math.max(1, (desc.width * scale).round()), targetHeight: math.max(1, (desc.height * scale).round()));
  final img = (await codec.getNextFrame()).image;
  final rec = ui.PictureRecorder();
  paintImage(
      canvas: Canvas(rec),
      rect: Rect.fromLTWH(0, 0, size.toDouble(), size.toDouble()),
      image: img,
      fit: BoxFit.contain,
      filterQuality: FilterQuality.medium);
  final out = await rec.endRecording().toImage(size, size);
  final data = await out.toByteData(format: ui.ImageByteFormat.png);
  img.dispose();
  out.dispose();
  codec.dispose();
  desc.dispose();
  buffer.dispose();
  return data!.buffer.asUint8List();
}

/// How many frames an image has (1 for a still).
Future<int> frameCount(Uint8List bytes) async {
  final buffer = await ui.ImmutableBuffer.fromUint8List(bytes);
  final desc = await ui.ImageDescriptor.encoded(buffer);
  final codec = await desc.instantiateCodec();
  final n = codec.frameCount;
  codec.dispose();
  desc.dispose();
  buffer.dispose();
  return n;
}

bool _isPng(Uint8List b) => b.length > 8 && b[0] == 0x89 && b[1] == 0x50 && b[2] == 0x4E && b[3] == 0x47;
bool _isWebp(Uint8List b) =>
    b.length > 12 && String.fromCharCodes(b.sublist(0, 4)) == 'RIFF' && String.fromCharCodes(b.sublist(8, 12)) == 'WEBP';
bool _isGif(Uint8List b) => b.length > 6 && String.fromCharCodes(b.sublist(0, 4)) == 'GIF8';

Future<void> uploadEmoji(BuildContext context, GuildStore store) async {
  PickedFile? file;
  Uint8List png;
  var animated = false;
  try {
    file = await NativeFiles.pick(images: true);
    if (file == null) return;
    final raw = await File(file.path).readAsBytes();
    final frames = await frameCount(raw);
    if (frames > 1 && _isGif(raw)) {
      store.showNotice('Animated GIFs need converting to APNG or animated WebP first: Signal stickers can’t be GIFs.');
      return;
    }
    if (frames > 1 && (_isPng(raw) || _isWebp(raw))) {
      // Animated APNG / WebP go up as they are, to keep moving.
      final tooBig = Pure.animatedEmojiTooBig(raw.length);
      if (tooBig != null) {
        store.showNotice(tooBig);
        return;
      }
      png = raw;
      animated = true;
    } else {
      png = await emojiPng(raw);
    }
  } catch (e) {
    store.showNotice(file == null ? '$e' : 'That image can’t be used: $e');
    return;
  }
  // Core's name from the file's, and its fallback.
  final picked = Pure.newEmoji(file.name);
  final name = TextEditingController(text: picked.name);
  var fallback = picked.fallback;
  final valid = RegExp(r'^[a-z0-9_]{2,32}$');
  final taken = store.emoji.map((e) => e['name']).toSet();
  if (!context.mounted) return;
  final ok = await showDialog<bool>(
    context: context,
    builder: (ctx) => StatefulBuilder(
      builder: (ctx, set) {
        final n = name.text.trim();
        final problem = !valid.hasMatch(n)
            ? '2–32 lowercase letters, digits or _'
            : taken.contains(n)
                ? ':$n: is taken'
                : null;
        return AlertDialog(
          title: const Text('Upload emoji'),
          content: SingleChildScrollView(
            child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
              Center(
                child: Container(
                  padding: const EdgeInsets.all(10),
                  decoration: BoxDecoration(color: Palette.rail, borderRadius: BorderRadius.circular(12)),
                  child: Image.memory(png, width: 72, height: 72),
                ),
              ),
              if (animated)
                Padding(
                  padding: const EdgeInsets.only(top: 6),
                  child: Center(child: Text('Animated', style: TextStyle(fontSize: 12, color: Palette.muted))),
                ),
              const SizedBox(height: 12),
              TextField(
                controller: name,
                autofocus: true,
                onChanged: (_) => set(() {}),
                decoration: InputDecoration(labelText: 'Name', prefixText: ':', suffixText: ':', errorText: problem),
              ),
              const SizedBox(height: 12),
              Row(children: [
                Expanded(
                  child: Text('Fallback for official Signal apps', style: TextStyle(color: Palette.muted)),
                ),
                OutlinedButton(
                  onPressed: () async {
                    final e = await showEmojiPicker(ctx, store);
                    if (e?.text != null) set(() => fallback = e!.text!);
                  },
                  child: EmojiGlyph(fallback, store: store, size: 22),
                ),
              ]),
            ]),
          ),
          actions: [
            TextButton(onPressed: () => Navigator.pop(ctx, false), child: const Text('Cancel')),
            FilledButton(onPressed: problem == null ? () => Navigator.pop(ctx, true) : null, child: const Text('Upload')),
          ],
        );
      },
    ),
  );
  if (ok != true) return;
  await store.run(() => store.guild.call('upload_emoji', {
        'server': store.serverId,
        'emoji': [
          {'name': name.text.trim(), 'image': base64Encode(png), 'fallback': fallback},
        ],
      }));
}

// --------------------------------------------------------- ownership, leaving

Future<void> showTransferOwnership(BuildContext context, GuildStore store, {Json? to}) async {
  var target = to;
  if (target == null) {
    final people = [
      for (final s in ((store.members?['sections'] as List?) ?? []).cast<Json>())
        for (final m in (s['members'] as List).cast<Json>())
          if (m['aci'] != store.me) m,
    ];
    target = await showModalBottomSheet<Json>(
      context: context,
      isScrollControlled: true,
      builder: (ctx) => SafeArea(
        child: ConstrainedBox(
          constraints: BoxConstraints(maxHeight: MediaQuery.sizeOf(ctx).height * 0.8),
          child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
            _sheetTitle('Transfer ownership to…'),
            Flexible(
              child: ListView(shrinkWrap: true, children: [
                for (final m in people)
                  ListTile(
                    leading: CircleAvatar(
                      backgroundColor: roleColor(m['color']) ?? avatarColor(m['aci'] as String),
                      child: EmojiText(initialOf(m['name'] as String?), store: store, style: const TextStyle(color: Colors.white)),
                    ),
                    title: EmojiText(m['name'] as String, store: store),
                    subtitle: Text(m['uses_client'] == true ? 'Uses sigcord' : 'Uses the official Signal app',
                        style: TextStyle(color: Palette.muted)),
                    onTap: () => Navigator.pop(ctx, m),
                  ),
              ]),
            ),
          ]),
        ),
      ),
    );
  }
  if (target == null || !context.mounted) return;
  if (await confirmAsk(
      context, store, Pure.transferOwnershipConfirm(target['name'] as String? ?? '', store.tree?['name'] as String? ?? 'the server'))) {
    await store.run(() => store.guild.call('transfer_ownership', {'server': store.serverId, 'member': target!['aci']}));
  }
}

/// Leave the open server, after the question asked of core.
Future<void> confirmLeave(BuildContext context, GuildStore store) async {
  if (await confirmAsk(context, store, Pure.leaveServerConfirm(store.tree?['name'] as String? ?? ''))) {
    await store.leaveServer();
  }
}

Future<void> showInvite(BuildContext context, GuildStore store) async {
  // Core's list: contacts not in the server nor banned, in order.
  final candidates = ((await store.guild.call('invite_candidates', {'server': store.serverId, 'query': ''})) as List).cast<Json>();
  if (!context.mounted) return;
  await showModalBottomSheet<void>(
    context: context,
    isScrollControlled: true,
    builder: (ctx) => _InviteSheet(store: store, candidates: candidates),
  );
}

/// The invite sheet: the link, then contacts to add, filtered as you type.
/// The list builds only the rows on screen (people can have hundreds).
class _InviteSheet extends StatefulWidget {
  const _InviteSheet({required this.store, required this.candidates});
  final GuildStore store;
  final List<Map<String, dynamic>> candidates;

  @override
  State<_InviteSheet> createState() => _InviteSheetState();
}

class _InviteSheetState extends State<_InviteSheet> {
  /// Core's matches for what's typed (null: nothing typed yet).
  List<Json>? found;
  int _asked = 0;

  Future<void> _search(String query) async {
    final n = ++_asked;
    final store = widget.store;
    final out = ((await store.guild.call('invite_candidates', {'server': store.serverId, 'query': query})) as List).cast<Json>();
    if (mounted && n == _asked) setState(() => found = out);
  }

  @override
  Widget build(BuildContext context) {
    final store = widget.store;
    final shown = found ?? widget.candidates;
    final keyboard = MediaQuery.viewInsetsOf(context).bottom;
    return Padding(
      padding: EdgeInsets.only(bottom: keyboard),
      child: SafeArea(
        child: ConstrainedBox(
          constraints: BoxConstraints(maxHeight: (MediaQuery.sizeOf(context).height - keyboard) * 0.85),
          child: Column(mainAxisSize: MainAxisSize.min, children: [
            Padding(
              padding: const EdgeInsets.all(16),
              child: Text('Invite people', style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
            ),
            // Out of the way while typing a name.
            if (keyboard == 0) ...[InviteLinkPanel(store: store), const Divider()],
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 4, 16, 0),
              child: Align(
                alignment: Alignment.centerLeft,
                child: Text('ADD FROM CONTACTS', style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
              ),
            ),
            if (widget.candidates.isEmpty)
              Padding(
                  padding: const EdgeInsets.all(24),
                  child: Text('Everyone in your contacts is already here.', style: TextStyle(color: Palette.muted)))
            else ...[
              Padding(
                padding: const EdgeInsets.fromLTRB(16, 8, 16, 4),
                child: TextField(
                  onChanged: _search,
                  decoration: const InputDecoration(
                      hintText: 'Search contacts', prefixIcon: Icon(Icons.search_rounded), isDense: true, border: OutlineInputBorder()),
                ),
              ),
              if (shown.isEmpty)
                Padding(padding: const EdgeInsets.all(24), child: Text('No one matches.', style: TextStyle(color: Palette.muted))),
              Flexible(
                child: ListView.builder(
                  shrinkWrap: true,
                  itemCount: shown.length,
                  itemBuilder: (ctx, i) {
                    final c = shown[i];
                    return ListTile(
                      leading: CircleAvatar(
                          backgroundColor: avatarColor(c['aci'] as String),
                          child: EmojiText(initialOf(c['name'] as String?), store: store)),
                      title: EmojiText(c['label'] as String, store: store),
                      // The number tells apart people with the same name.
                      subtitle: Text(c['number'] as String? ?? 'Adds them to every open channel’s Signal group',
                          maxLines: 1, overflow: TextOverflow.ellipsis),
                      trailing: const Icon(Icons.person_add_alt_1_rounded),
                      onTap: () {
                        Navigator.pop(context);
                        store.run(() => store.guild.call('invite', {'server': store.serverId, 'member': c['aci'], 'sync': true}));
                      },
                    );
                  },
                ),
              ),
            ],
          ]),
        ),
      ),
    );
  }
}

Future<void> showMemberSheet(BuildContext context, GuildStore store, Map<String, dynamic> m) async {
  final self = m['aci'] == store.me;
  final aci = m['aci'] as String;
  // Core's answer (member_actions): what we may do to them, below our rank
  // as core enforces it, and the roles to show (theirs, and any we may give).
  Json can = const {};
  try {
    can = await store.guild.call('member_actions', {'server': store.serverId, 'member': aci}) as Json;
  } catch (_) {}
  bool may(String what) => can[what] == true;
  final name = m['name'] as String;
  final until = m['timed_out_until'] as int?;
  final timedOut = until != null && until > DateTime.now().millisecondsSinceEpoch;
  final blocked = !self && (await store.blockedList()).any((b) => b['aci'] == aci);
  Json? profile;
  try {
    profile = await store.guild.call('profile', {'member': aci}) as Json;
  } catch (_) {}
  final about = [profile?['about_emoji'] as String? ?? '', profile?['about'] as String? ?? ''].where((s) => s.trim().isNotEmpty).join(' ');
  final status = statusLine(m);
  if (!context.mounted) return;
  final roles = ((can['roles'] as List?) ?? const []).cast<Json>();
  final has = {for (final r in roles) if (r['has'] == true) r['id'] as String};
  await showModalBottomSheet<void>(
    context: context,
    isScrollControlled: true,
    builder: (ctx) => SafeArea(
      child: StatefulBuilder(
        builder: (ctx, set) => SingleChildScrollView(
          padding: const EdgeInsets.all(16),
          child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
            Row(children: [
              // Their photo, full size, on a tap (as the profile card's).
              GestureDetector(
                key: const ValueKey('member-photo'),
                onTap: () => viewAvatar(ctx, store, aci, name),
                child: PersonAvatar(
                    store: store,
                    name: name,
                    seed: aci,
                    radius: 26,
                    color: roleColor(m['color']),
                    presence: m['presence'] as String?,
                    ring: Palette.sidebar),
              ),
              const SizedBox(width: 12),
              Expanded(
                child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                  EmojiText(m['name'] as String,
                      store: store, style: TextStyle(fontSize: 20, fontWeight: FontWeight.w800, color: Palette.header)),
                  Text(
                      [
                        if (Pure.presenceLabel(m['presence'] as String?).isNotEmpty) Pure.presenceLabel(m['presence'] as String?),
                        m['uses_client'] == true ? 'Uses sigcord' : 'Uses the official Signal app',
                      ].join(' · '),
                      style: TextStyle(color: Palette.muted)),
                  if (timedOut)
                    Row(children: [
                      Icon(Icons.timer_off_outlined, size: 14, color: Palette.danger),
                      const SizedBox(width: 4),
                      Flexible(
                          child:
                              Text('Timed out until ${Pure.whenLabel(until)}', style: TextStyle(fontSize: 12.5, color: Palette.danger))),
                    ]),
                ]),
              ),
            ]),
            if (status != null) ...[
              const SizedBox(height: 10),
              Container(
                width: double.infinity,
                padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
                decoration: BoxDecoration(color: Palette.rail, borderRadius: BorderRadius.circular(8)),
                child: EmojiText(status, store: store, style: TextStyle(color: Palette.text)),
              ),
            ],
            if (about.isNotEmpty) ...[
              const SizedBox(height: 10),
              Text('ABOUT', style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
              const SizedBox(height: 2),
              EmojiText(about, store: store, style: TextStyle(color: Palette.text)),
            ],
            // Opening one closes the sheet; the trays reset for the new chat.
            if (!self) ...[const SizedBox(height: 10), inCommonFor(store, aci, sheet: ctx)],
            if (!self) ...[
              const SizedBox(height: 12),
              Row(children: [
                Expanded(
                  child: FilledButton.icon(
                    onPressed: () {
                      Navigator.pop(ctx);
                      Navigator.of(context).maybePop();
                      store.openDm(aci);
                    },
                    icon: const Icon(Icons.chat_bubble_rounded, size: 18),
                    label: const Text('Message'),
                  ),
                ),
                const SizedBox(width: 8),
                OutlinedButton.icon(
                  onPressed: () {
                    Navigator.pop(ctx);
                    showSafetyNumber(context, store, aci, name);
                  },
                  icon: const Icon(Icons.verified_user_outlined, size: 18),
                  label: const Text('Safety number'),
                ),
              ]),
            ],
            if (roles.isNotEmpty) ...[
              const SizedBox(height: 16),
              Text('ROLES', style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
              const SizedBox(height: 6),
            ],
            Wrap(spacing: 6, runSpacing: 4, children: [
              for (final r in roles)
                FilterChip(
                  avatar: CircleAvatar(backgroundColor: roleColor(r['color']), radius: 6),
                  label: roleLabel(store, r),
                  selected: has.contains(r['id']),
                  onSelected: r['toggle'] == true
                      ? (v) {
                          set(() => v ? has.add(r['id'] as String) : has.remove(r['id']));
                          store.run(
                              () => store.guild.call('set_role', {'server': store.serverId, 'member': m['aci'], 'role': r['id'], 'on': v}));
                        }
                      : null,
                ),
            ]),
            if (!self && !store.isHome && store.channel?['can_send'] == true)
              AppsTiles(store: store, kind: 'user', onUse: (name) {
                Navigator.pop(ctx);
                store.useOnMember(aci, name);
              }),
            if (may('nickname') || may('transfer')) ...[
              const SizedBox(height: 12),
              const Divider(),
              if (self && may('nickname'))
                ListTile(
                  leading: const Icon(Icons.badge_rounded),
                  title: const Text('Change nickname'),
                  onTap: () {
                    Navigator.pop(ctx);
                    showNickname(context, store);
                  },
                ),
              if (!self && may('nickname'))
                ListTile(
                  leading: const Icon(Icons.badge_rounded),
                  title: const Text('Set nickname'),
                  subtitle: const Text('How they appear in this server'),
                  onTap: () {
                    Navigator.pop(ctx);
                    _memberNickname(context, store, m);
                  },
                ),
              if (may('transfer'))
                ListTile(
                  leading: const Icon(Icons.workspace_premium_rounded),
                  title: EmojiText('Transfer ownership to ${m['name']}', store: store),
                  onTap: () {
                    Navigator.pop(ctx);
                    showTransferOwnership(context, store, to: m);
                  },
                ),
            ],
            if (may('kick') || may('ban') || may('timeout') || may('untimeout')) ...[
              const SizedBox(height: 12),
              const Divider(),
              if (may('untimeout'))
                ListTile(
                  leading: const Icon(Icons.timer_outlined),
                  title: const Text('Remove timeout'),
                  onTap: () {
                    Navigator.pop(ctx);
                    store.timeoutMember(aci, null);
                  },
                ),
              if (may('timeout'))
                ListTile(
                  leading: Icon(Icons.timer_off_outlined, color: Palette.danger),
                  title: EmojiText(timedOut ? 'Change timeout' : 'Time out $name',
                      store: store, style: TextStyle(color: Palette.danger)),
                  subtitle: const Text('They can read, but not post or react'),
                  onTap: () {
                    Navigator.pop(ctx);
                    _timeout(context, store, m, can['timeout_reason'] as Json?);
                  },
                ),
              // Kick and Ban are red where their questions are
              // (Confirm.danger, from core).
              if (may('kick'))
                ListTile(
                  leading: Icon(Icons.logout_rounded, color: _red(can['kick_confirm'])),
                  title: EmojiText('Kick ${m['name']}', store: store, style: TextStyle(color: _red(can['kick_confirm']))),
                  subtitle: const Text('Removes them from every channel’s Signal group'),
                  onTap: () => _confirmed(context, ctx, store, can['kick_confirm'] as Json?,
                      (why) => store.run(() => store.guild.call('kick', {'server': store.serverId, 'member': m['aci'], if (why.isNotEmpty) 'reason': why}))),
                ),
              if (may('ban'))
                ListTile(
                  leading: Icon(Icons.block_rounded, color: _red(can['ban_confirm'])),
                  title: EmojiText('Ban ${m['name']}', store: store, style: TextStyle(color: _red(can['ban_confirm']))),
                  onTap: () => _confirmed(context, ctx, store, can['ban_confirm'] as Json?,
                      (why) => store.run(() => store.guild.call('ban', {'server': store.serverId, 'member': m['aci'], if (why.isNotEmpty) 'reason': why}))),
                ),
            ],
            if (!self) ...[
              const Divider(),
              if (!store.isHome) reportMemberTile(context, ctx, store, aci, name),
              blockTile(context, ctx, store, aci, name, blocked),
            ],
          ]),
        ),
      ),
    ),
  );
}

/// Red for an action whose question is (its `danger`), else the theme's.
Color? _red(Object? ask) => ask is Map && ask['danger'] == true ? Palette.danger : null;

/// Kick or Ban from a member's sheet: close it, ask first (the question
/// and its optional reason come with the member's actions), then do it
/// with what was typed.
Future<void> _confirmed(BuildContext context, BuildContext sheet, GuildStore store, Json? ask, Future<void> Function(String why) act) async {
  Navigator.pop(sheet);
  if (ask == null) return;
  final why = await confirmModeration(context, store, ask);
  if (why != null) await act(why);
}

const _timeouts = <(String, Duration)>[
  ('60 seconds', Duration(seconds: 60)),
  ('5 minutes', Duration(minutes: 5)),
  ('10 minutes', Duration(minutes: 10)),
  ('1 hour', Duration(hours: 1)),
  ('1 day', Duration(days: 1)),
  ('1 week', Duration(days: 7)),
];

/// Time Out's lengths, with the optional Reason box above them when core
/// gives one (`field`): whichever length is tapped takes what was typed.
Future<void> _timeout(BuildContext context, GuildStore store, Json m, Json? field) async {
  final why = TextEditingController();
  final d = await showModalBottomSheet<Duration>(
    context: context,
    // Room for the keyboard under the box.
    isScrollControlled: true,
    builder: (ctx) => Padding(
      padding: EdgeInsets.only(bottom: MediaQuery.viewInsetsOf(ctx).bottom),
      child: SafeArea(
        child: SingleChildScrollView(
          child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 16, 16, 4),
              child: EmojiText('Time out ${m['name']}',
                  store: store, style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
            ),
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 0, 16, 8),
              child: Text('They stay in every channel and can read, but our apps won’t let them post or react until it ends.',
                  style: TextStyle(color: Palette.muted)),
            ),
            if (field != null) Padding(padding: const EdgeInsets.fromLTRB(16, 0, 16, 4), child: reasonBox(why, field)),
            for (final (label, d) in _timeouts)
              ListTile(dense: true, leading: const Icon(Icons.timer_outlined), title: Text(label), onTap: () => Navigator.pop(ctx, d)),
          ]),
        ),
      ),
    ),
  );
  if (d != null) await store.timeoutMember(m['aci'] as String, DateTime.now().add(d), reason: why.text);
}

Future<void> _memberNickname(BuildContext context, GuildStore store, Json m) async {
  final c = TextEditingController(text: m['name'] as String? ?? '');
  final v = await showDialog<String>(
    context: context,
    builder: (ctx) => AlertDialog(
      title: EmojiText('Nickname for ${m['name']}', store: store),
      content: TextField(
        controller: c,
        autofocus: true,
        maxLength: 32,
        decoration: const InputDecoration(helperText: 'Leave empty to use their Signal name'),
      ),
      actions: [
        TextButton(onPressed: () => Navigator.pop(ctx), child: const Text('Cancel')),
        FilledButton(onPressed: () => Navigator.pop(ctx, c.text), child: const Text('Save')),
      ],
    ),
  );
  if (v != null) await store.setMemberNickname(m['aci'] as String, v.trim().isEmpty ? null : v.trim());
}

/// A role's name with its badge emoji (as Twemoji) in front.
Widget roleLabel(GuildStore store, Map<String, dynamic> r) {
  final emoji = r['emoji'] as String?;
  return Row(mainAxisSize: MainAxisSize.min, children: [
    if (emoji != null && emoji.isNotEmpty) ...[EmojiGlyph(emoji, store: store, size: 16), const SizedBox(width: 4)],
    EmojiText(r['name'] as String, store: store),
  ]);
}

/// A one-emoji field (server icon, role badge). Drawn with Twemoji like the
/// rest of the app, since text fields fall back to the system emoji font,
/// which isn't always found (iOS 26 shows boxes), and filled from the
/// emoji picker rather than typed.
class EmojiField extends StatelessWidget {
  const EmojiField({super.key, required this.controller, required this.store, required this.label, this.helper});
  final TextEditingController controller;
  final GuildStore store;
  final String label;
  final String? helper;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder<TextEditingValue>(
        valueListenable: controller,
        builder: (context, value, _) {
          final text = value.text.trim();
          Future<void> pick() async {
            final e = await showEmojiPicker(context, store);
            if (e?.text != null) controller.text = e!.text!;
          }

          return Semantics(
            button: true,
            label: text.isEmpty ? label : '$label: $text',
            child: InkWell(
              onTap: pick,
              borderRadius: BorderRadius.circular(8),
              child: InputDecorator(
                isEmpty: text.isEmpty,
                decoration: InputDecoration(
                  labelText: label,
                  helperText: helper,
                  suffixIcon: Row(mainAxisSize: MainAxisSize.min, children: [
                    if (text.isNotEmpty) IconButton(tooltip: 'Clear', icon: const Icon(Icons.close), onPressed: controller.clear),
                    IconButton(tooltip: 'Pick an emoji', icon: const Icon(Icons.emoji_emotions_outlined), onPressed: pick),
                  ]),
                ),
                child: text.isEmpty
                    ? const SizedBox(height: 24)
                    : Align(
                        alignment: Alignment.centerLeft,
                        child: EmojiText(text, store: store, style: const TextStyle(fontSize: 22)),
                      ),
              ),
            ),
          );
        },
      );
}
