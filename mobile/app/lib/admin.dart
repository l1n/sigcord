// Server management: create and edit the server, channels, categories and
// roles, assign roles, invite, kick, ban and unban, server emoji, nicknames,
// following opt-in channels, ownership, leaving and deleting. Changes become manifest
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
import 'chat_media.dart' show chatMediaTile;
import 'chat_style_page.dart' show chatStyleTile;
import 'commands.dart';
import 'copy_ids.dart';
import 'delete_server.dart';
import 'pictures.dart';
import 'row_sheet.dart';
import 'screen_reader.dart' show Said;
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
import 'notify_menu.dart';
import 'onboarding.dart';
import 'overrides.dart';
import 'person_menu.dart' show personActions, personTiles;
import 'profiles.dart';
import 'pure.dart';
import 'reports.dart';
import 'templates.dart';
import 'store.dart';
import 'theme.dart';
import 'webhooks.dart';

/// A word of a page of the server's, asked of core (guild_core::server_words).
String _w(String page, String key) => Pure.serverWords(page)[key] as String;

Future<void> showServerMenu(BuildContext context, GuildStore store) async {
  // Core's answers: what we may do here, and which settings pages we'd see.
  bool can(String what) => store.can(what);
  bool cap(String page) => store.cap(page);
  final owner = store.isOwner;
  void go(BuildContext ctx, void Function() f) {
    Navigator.pop(ctx);
    f();
  }

  // The mute and notification rows, from core (notify_menu.dart).
  final notify = await NotifyMenu.load(store, store.serverId!, {'kind': 'server'});
  if (!context.mounted) return;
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
                  // Core's words, the computer's menu's too.
                  title: Text(Pure.appWords['invite_people'] as String),
                  subtitle: Text(store.tree?['invite_link'] != null ? _w('overview', 'with_link') : _w('overview', 'without_link')),
                  onTap: () => go(ctx, () => showInvite(context, store))),
            if (cap('join_requests'))
              ListTile(
                  leading: Badge(
                    isLabelVisible: ((store.tree?['join_requests'] as int?) ?? 0) > 0,
                    label: Text('${store.tree?['join_requests']}'),
                    child: const Icon(Icons.how_to_reg_rounded),
                  ),
                  title: Text(Pure.page('join_requests')),
                  subtitle: Text(_w('overview', 'join_requests_line')),
                  onTap: () => go(ctx, () => showJoinRequests(context, store))),
            ReportsTile(store: store, onTap: () => go(ctx, () => showReports(context, store))),
            ListTile(
                leading: const Icon(Icons.event_rounded),
                title: Text(store.eventsSummary['label'] as String),
                subtitle: can('manage_events') ? Text(_w('overview', 'events_line')) : null,
                onTap: () => go(ctx, () => showEvents(context, store))),
            ...notifyTiles(context, ctx, store, notify),
            chatStyleTile(context, ctx, store, 'server:${store.serverId}'),
            // Core's: some settings page is ours (the computer's rule too),
            // not only its overview. Webhooks and follows are in it.
            if (cap('settings'))
              ListTile(
                  key: const ValueKey('menu-server-settings'),
                  leading: const Icon(Icons.settings_rounded),
                  title: Text(Pure.appWords['server_settings'] as String),
                  subtitle: cap('overview') ? Text(_w('overview', 'overview_line')) : null,
                  onTap: () => go(ctx, () => showServerSettings(context, store))),
            if (cap('discovery'))
              ListTile(
                  leading: const Icon(Icons.explore_outlined),
                  title: Text(Pure.page('discovery')),
                  subtitle: Text(_w('overview', 'discovery_line')),
                  onTap: () => go(ctx, () => showDiscoverySettings(context, store))),
            if (cap('audit'))
              ListTile(
                  leading: const Icon(Icons.history_rounded),
                  title: Text(Pure.page('audit')),
                  subtitle: Text(_w('overview', 'audit_line')),
                  onTap: () => go(ctx, () => showAuditLog(context, store))),
            if (cap('automod'))
              ListTile(
                  leading: const Icon(Icons.shield_outlined),
                  title: Text(Pure.page('automod')),
                  subtitle: Text(_w('overview', 'automod_line')),
                  onTap: () => go(ctx, () => showAutomod(context, store))),
            if (cap('rules'))
              ListTile(
                  leading: const Icon(Icons.rule_rounded),
                  title: Text(Pure.page('rules')),
                  subtitle: Text(_w('overview', 'rules_line')),
                  onTap: () => go(ctx, () => showRulesEditor(context, store))),
            if (store.hasOnboarding)
              ListTile(
                  leading: const Icon(Icons.checklist_rounded),
                  title: Text(_w('overview', 'channels_and_roles')),
                  subtitle: Text(_w('overview', 'channels_and_roles_line')),
                  onTap: () => go(ctx, () => showChannelsAndRoles(context, store))),
            if (!cap('rules') && ((store.tree?['rules'] as List?) ?? []).isNotEmpty)
              ListTile(
                  leading: const Icon(Icons.rule_rounded),
                  title: Text(_w('overview', 'server_rules')),
                  onTap: () => go(ctx, () => showRulesSheet(context, store))),
            if (can('manage_channels')) ...[
              ListTile(
                  leading: const Icon(Icons.add_comment_rounded),
                  title: Text(Pure.menuWords['create_channel'] as String),
                  subtitle: Text(_w('overview', 'channel_line')),
                  onTap: () => go(ctx, () => showCreateChannel(context, store))),
              ListTile(
                  leading: const Icon(Icons.create_new_folder_rounded),
                  title: Text(Pure.menuWords['create_category'] as String),
                  onTap: () => go(ctx, () => _createCategory(context, store))),
            ],
            if (cap('roles'))
              ListTile(
                  leading: const Icon(Icons.shield_rounded),
                  title: Text(Pure.page('roles')),
                  subtitle: Text(_w('overview', 'roles_line')),
                  onTap: () => go(ctx, () => showRoles(context, store))),
            if (cap('emoji'))
              ListTile(
                  leading: const Icon(Icons.add_reaction_rounded),
                  title: Text(Pure.page('emoji')),
                  subtitle: Text(_w('overview', 'emoji_line')),
                  onTap: () => go(ctx, () => showEmojiManager(context, store))),
            if (cap('bans'))
              ListTile(
                  leading: const Icon(Icons.gavel_rounded),
                  title: Text(Pure.page('bans')),
                  onTap: () => go(ctx, () => showBans(context, store))),
            ListTile(
                leading: const Icon(Icons.badge_rounded),
                title: Text(Pure.menuWords['edit_server_profile'] as String),
                subtitle: Text(_w('overview', 'own_profile_line')),
                onTap: () => go(ctx, () => showNickname(context, store))),
            ListTile(
                leading: const Icon(Icons.sync_rounded),
                title: Text(_w('overview', 'resync')),
                onTap: () => go(ctx, () => store.run(() => store.guild.call('request_sync', {'server': store.serverId})))),
            if (owner)
              ListTile(
                  leading: Icon(Icons.workspace_premium_rounded, color: Palette.danger),
                  title: Text(Pure.menuWords['transfer_ownership'] as String, style: TextStyle(color: Palette.danger)),
                  onTap: () => go(ctx, () => showTransferOwnership(context, store)))
            // Core's: a server, not ours (the computer's menus too).
            else if (store.tree?['can_leave'] == true)
              ListTile(
                  leading: Icon(Icons.logout_rounded, color: Palette.danger),
                  title: Text(Pure.appWords['leave_server'] as String, style: TextStyle(color: Palette.danger)),
                  onTap: () => go(ctx, () => confirmLeave(context, store))),
            // Developer Mode's ids (copy_ids.dart).
            CopyTiles(store: store, target: {'kind': 'server', 'server': store.serverId}),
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
      scrollable: true,
      title: Text(title),
      content: Text(body, style: TextStyle(color: Palette.muted)),
      actions: [
        TextButton(onPressed: () => Navigator.pop(ctx, false), child: Text(Pure.button('cancel'))),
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
  final icon = TextEditingController(text: _w('overview', 'new_icon'));
  final ok = await showDialog<bool>(
    context: context,
    builder: (ctx) => AlertDialog(
      scrollable: true,
      title: Text(_w('overview', 'create_title')),
      content: Column(mainAxisSize: MainAxisSize.min, children: [
        Text(_w('overview', 'create_note'), style: TextStyle(color: Palette.muted)),
        const SizedBox(height: 12),
        TextField(controller: name, autofocus: true, decoration: InputDecoration(labelText: _w('overview', 'name'))),
        const SizedBox(height: 8),
        EmojiField(controller: icon, store: store, label: _w('overview', 'icon_emoji')),
      ]),
      actions: [
        TextButton(onPressed: () => Navigator.pop(ctx, false), child: Text(Pure.button('cancel'))),
        FilledButton(onPressed: () => Navigator.pop(ctx, true), child: Text(_w('overview', 'create'))),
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
      scrollable: true,
      title: Text(Pure.menuWords['create_category'] as String),
      content: TextField(
          controller: name,
          autofocus: true,
          decoration: InputDecoration(labelText: Pure.menuWords['category_name'] as String),
          onSubmitted: (_) => Navigator.pop(ctx, true)),
      actions: [
        TextButton(onPressed: () => Navigator.pop(ctx, false), child: Text(Pure.button('cancel'))),
        FilledButton(onPressed: () => Navigator.pop(ctx, true), child: Text(_w('overview', 'create'))),
      ],
    ),
  );
  if (ok != true || name.text.trim().isEmpty) return;
  await store.run(() => store.guild.call('create_category', {'server': store.serverId, 'name': name.text.trim()}));
}

/// A category's sheet (long-press it): its mute and notification rows
/// from core (notify_menu.dart) for everyone, then, with manage_channels,
/// edit (rename) it, add a channel to it, or delete it, in Discord's
/// order, its words from menu_words. Its channels stay, as in Discord,
/// among the uncategorised.
Future<void> showCategorySheet(BuildContext context, GuildStore store, Json cat) async {
  final id = cat['id'] as String?;
  final server = store.serverId;
  if (id == null || server == null) return;
  final manage = store.can('manage_channels');
  final notify = await NotifyMenu.load(store, Pure.categoryTarget(server, id), {'kind': 'category'});
  if (!context.mounted) return;
  final pick = await showRows<String>(context, (ctx) => [
    Padding(
      padding: const EdgeInsets.all(16),
      child: EmojiText((cat['name'] as String? ?? '').toUpperCase(),
          store: store, style: TextStyle(fontSize: 16, fontWeight: FontWeight.w800, color: Palette.header)),
    ),
    ...notifyTiles(context, ctx, store, notify),
    if (manage) ...[
      ListTile(
          leading: const Icon(Icons.edit_rounded),
          title: Text(Pure.menuWords['edit_category'] as String),
          onTap: () => Navigator.pop(ctx, 'rename')),
      ListTile(
          leading: const Icon(Icons.add_comment_rounded),
          title: Text(Pure.menuWords['create_channel'] as String),
          onTap: () => Navigator.pop(ctx, 'channel')),
      ListTile(
          leading: Icon(Icons.delete_rounded, color: Palette.danger),
          title: Text(Pure.menuWords['delete_category'] as String, style: TextStyle(color: Palette.danger)),
          onTap: () => Navigator.pop(ctx, 'delete')),
    ],
    // Developer Mode's ids (copy_ids.dart).
    CopyTiles(store: store, target: {'kind': 'category', 'server': store.serverId, 'category': id}),
  ]);
  if (pick == null || !context.mounted) return;
  switch (pick) {
    case 'channel':
      await showCreateChannel(context, store, category: id);
    case 'rename':
      final name = TextEditingController(text: cat['name'] as String? ?? '');
      final ok = await showDialog<bool>(
        context: context,
        builder: (ctx) => AlertDialog(
          scrollable: true,
          title: Text(Pure.menuWords['edit_category'] as String),
          content: TextField(
              controller: name,
              autofocus: true,
              decoration: InputDecoration(labelText: Pure.menuWords['category_name'] as String),
              onSubmitted: (_) => Navigator.pop(ctx, true)),
          actions: [
            TextButton(onPressed: () => Navigator.pop(ctx, false), child: Text(Pure.button('cancel'))),
            FilledButton(onPressed: () => Navigator.pop(ctx, true), child: Text(Pure.button('save'))),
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
  // Core's pick: a new voice channel under the category for them if there
  // is one, else the first category.
  // Again whenever the kind changes, until one is picked; the one whose "+"
  // was pressed stays, as Discord's does.
  String? shelf(String kind) => Pure.defaultCategory([
        for (final c in cats)
          {'id': c['id'], 'name': c['name'] ?? '', 'kinds': [for (final ch in (c['channels'] as List?) ?? const []) (ch as Map)['kind'] ?? 'text']}
      ], kind);
  var ours = !editing && category == null;
  String? cat = editing ? current!['category'] as String? : category ?? shelf(kind);
  if (cat != null && !cats.any((c) => c['id'] == cat)) cat = null;
  final wasKind = current?['kind'] as String? ?? kind;
  kind = wasKind;
  final picked = <String>{...((current?['roles'] as List?) ?? const []).cast<String>()};
  var private = picked.isNotEmpty;
  var optIn = current?['opt_in'] == true;
  var slowmode = (current?['slowmode'] as int?) ?? 0;
  final wasForum = current?['forum'] == true;
  final wasMedia = current?['media'] == true;
  // Core's kinds, Discord's six one at a time (the computer's too); a kind
  // from a newer app stays a choice and is left alone on save.
  final wasKey = Pure.channelKindKey(wasKind, forum: wasForum, media: wasMedia);
  var key = wasKey;
  final kindChoices = Pure.channelKindChoices(wasKey);
  var ageRestricted = current?['age_restricted'] == true;
  final wasDirectory = current?['directory'] == true;
  var directory = wasDirectory;
  var tags = ((current?['tags'] as List?) ?? const []).cast<String>().toList();
  // Core's lengths (Pure.slowmodeChoices), the desktop's too; one set
  // elsewhere (a bot, a template) stays a choice, so saving another change
  // keeps it.
  final slowChoices = Pure.slowmodeChoices(slowmode);
  final roles = _roles(store);
  if (!context.mounted) return;
  final ok = await showDialog<bool>(
    context: context,
    builder: (ctx) => StatefulBuilder(
      builder: (ctx, set) => AlertDialog(
        title: Text(Pure.menuWords[editing ? 'edit_channel' : 'create_channel'] as String),
        content: SingleChildScrollView(
          child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
            TextField(
                controller: name,
                autofocus: !editing,
                decoration: InputDecoration(labelText: _w('channel', 'name'), prefixText: isCallChannel(key) ? null : '# ')),
            if (editing) ...[
              const SizedBox(height: 8),
              TextField(controller: topic, maxLines: 3, minLines: 1, decoration: InputDecoration(labelText: _w('channel', 'topic'))),
            ],
            const SizedBox(height: 10),
            if (cats.isNotEmpty)
              DropdownButtonFormField<String?>(
                initialValue: cat,
                decoration: InputDecoration(labelText: _w('channel', 'category')),
                items: [
                  DropdownMenuItem(value: null, child: Text(_w('channel', 'no_category'))),
                  for (final c in cats) DropdownMenuItem(value: c['id'] as String, child: EmojiText(c['name'] as String, store: store)),
                ],
                onChanged: (v) => set(() {
                  cat = v;
                  ours = false;
                }),
              ),
            const SizedBox(height: 8),
            Wrap(spacing: 6, runSpacing: 4, children: [
              for (final c in kindChoices)
                ChoiceChip(
                  label: Text(c['label'] as String),
                  selected: key == c['key'],
                  onSelected: (_) => set(() {
                    key = c['key'] as String;
                    if (ours) cat = shelf(key);
                  }),
                ),
            ]),
            for (final c in kindChoices)
              if (c['key'] == key && (c['help'] as String).isNotEmpty)
                Padding(
                  padding: const EdgeInsets.only(top: 8),
                  child: Text(c['help'] as String, style: TextStyle(color: Palette.muted, fontSize: 12.5)),
                ),
            if (editing) ...[
              const SizedBox(height: 10),
              DropdownButtonFormField<int>(
                initialValue: slowmode,
                decoration: InputDecoration(
                  labelText: _w('channel', 'slowmode'),
                  // What the length picked does, as on the computer.
                  helperText: Pure.serverLine('slowmode_note', {'secs': slowmode}),
                  helperMaxLines: 4,
                ),
                items: [for (final c in slowChoices) DropdownMenuItem(value: c['secs'] as int, child: Text(c['label'] as String))],
                onChanged: (v) => set(() => slowmode = v ?? 0),
              ),
              // Core's rule, the computer's too: a text or announcement chat.
              if (Pure.directoryOk(key))
                SwitchListTile(
                  contentPadding: EdgeInsets.zero,
                  title: Text(_w('channel', 'directory')),
                  subtitle: Text(_w('channel', 'directory_note')),
                  value: directory,
                  onChanged: (v) => set(() => directory = v),
                ),
            ],
            if (key == 'forum' || key == 'media') TagEditor(store: store, tags: tags, onChanged: (t) => set(() => tags = t)),
            SwitchListTile(
              contentPadding: EdgeInsets.zero,
              title: Text(_w('channel', 'age')),
              subtitle: Text(_w('channel', 'age_note')),
              value: ageRestricted,
              onChanged: (v) => set(() => ageRestricted = v),
            ),
            SwitchListTile(
              contentPadding: EdgeInsets.zero,
              title: Text(_w('channel', 'opt_in')),
              subtitle: Text(_w('channel', 'opt_in_note')),
              value: optIn,
              onChanged: (v) => set(() => optIn = v),
            ),
            SwitchListTile(
              contentPadding: EdgeInsets.zero,
              title: Text(_w('channel', 'private')),
              subtitle: Text(_w('channel', 'private_note')),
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
          TextButton(onPressed: () => Navigator.pop(ctx, false), child: Text(Pure.button('cancel'))),
          FilledButton(onPressed: () => Navigator.pop(ctx, true), child: Text(editing ? Pure.button('save') : _w('overview', 'create'))),
        ],
      ),
    ),
  );
  if (ok != true || name.text.trim().isEmpty) return;
  final visible = private ? picked.toList() : <String>[];
  // What the kind picked saves (core's); one left as it was is saved as it was.
  final parts = key == wasKey ? {'kind': wasKind, 'forum': wasForum, 'media': wasMedia} : Pure.channelKindParts(key);
  kind = parts['kind'] as String;
  final forum = parts['forum'] == true, media = parts['media'] == true;
  // A kind that can't be a directory isn't one any more.
  if (!Pure.directoryOk(key)) directory = false;
  if (!editing) {
    await store.run(() => store.guild.call('create_channel', {
          'server': store.serverId,
          'name': name.text.trim(),
          'category': cat,
          'kind': kind,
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
      store.showNotice(Pure.serverLine('directory_set', {'name': name.text.trim(), 'on': directory}));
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
    if (ch['kind'] == 'announcement') _w('channel', 'is_announcement'),
    if (ch['kind'] == 'voice') _w('channel', 'is_voice'),
    if (ch['kind'] == 'stage') _w('channel', 'is_stage'),
    if (ch['locked'] == true) _w('channel', 'is_private'),
    if (optIn) _w('channel', 'opt_in'),
    if (optIn && following && !joined) _w('channel', 'waiting'),
    if (!optIn && !joined) _w('channel', 'not_in_group'),
  ];
  // The mute and notification rows, from core (notify_menu.dart).
  final notify = await NotifyMenu.load(store, ch['group'] as String, channelPlace(store, ch));
  if (!context.mounted) return;
  await showRows<void>(context, (ctx) => [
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
    if (ch['can_mark_unread'] == true) markUnreadChatTile(ctx, store, ch),
    if (ch['timer_note'] is String) timerNoteTile(ch),
    if (ch['age_gate'] != true && (joined || !optIn)) chatMediaTile(context, ctx, store, ch),
    ...notifyTiles(context, ctx, store, notify),
    chatStyleTile(context, ctx, store, 'chat:${ch['group']}'),
    if (ch['can_follow'] == true)
      ListTile(
        leading: const Icon(Icons.add_circle_outline_rounded),
        title: Text(_w('channel', 'follow')),
        subtitle: Text(_w('channel', 'follow_note')),
        onTap: () {
          Navigator.pop(ctx);
          store.follow(ch, true);
        },
      ),
    if (ch['kind'] == 'announcement' && store.channel?['group'] == ch['group'] && store.followTargets.isNotEmpty)
      ListTile(
        leading: const Icon(Icons.campaign_outlined),
        title: Text(_w('follows', 'into_other')),
        subtitle: Text(_w('follows', 'into_other_note')),
        onTap: () {
          Navigator.pop(ctx);
          showFollowPicker(context, store);
        },
      ),
    if (optIn && following)
      ListTile(
        leading: const Icon(Icons.remove_circle_outline_rounded),
        title: Text(_w('channel', 'unfollow')),
        subtitle: Text(_w('channel', 'unfollow_note')),
        onTap: () {
          Navigator.pop(ctx);
          confirmUnfollow(context, store, ch);
        },
      ),
    if (manage) ...[
      ListTile(
        leading: const Icon(Icons.edit_rounded),
        title: Text(Pure.menuWords['edit_channel'] as String),
        onTap: () {
          Navigator.pop(ctx);
          showChannelEditor(context, store, channel: ch);
        },
      ),
      // Overrides are manage_roles in core (the computer's
      // Permissions page asks the same): Manage Channels alone got a
      // page whose every change core refused.
      if (store.can('manage_roles'))
        ListTile(
          leading: const Icon(Icons.admin_panel_settings_outlined),
          title: Text(Pure.menuWords['permissions'] as String),
          subtitle: Text(_w('channel', 'permissions_note')),
          onTap: () {
            Navigator.pop(ctx);
            showChannelPermissions(context, store, ch);
          },
        ),
      ListTile(
        leading: Icon(Icons.delete_outline_rounded, color: Palette.danger),
        title: Text(Pure.menuWords['delete_channel'] as String, style: TextStyle(color: Palette.danger)),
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
        child: Text(_w('channel', 'roles_decide'), style: TextStyle(color: Palette.muted)),
      ),
    // Developer Mode's ids (copy_ids.dart).
    CopyTiles(store: store, target: {'kind': 'channel', 'group': ch['group']}),
    const SizedBox(height: 8),
  ]);
}

Future<void> confirmUnfollow(BuildContext context, GuildStore store, Json ch) async {
  // Core's question, the desktop's too.
  if (await confirmAsk(context, store, Pure.unfollowChannelConfirm(ch['name'] as String? ?? ''))) {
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
                Expanded(child: _sheetTitle(Pure.page('roles'))),
                Padding(
                  padding: const EdgeInsets.only(right: 12, top: 8),
                  child: FilledButton.icon(
                    onPressed: () => showRoleEditor(context, store),
                    icon: const Icon(Icons.add, size: 18),
                    label: Text(_w('roles', 'create')),
                  ),
                ),
              ]),
              if (roles.isEmpty)
                Padding(padding: const EdgeInsets.all(24), child: Text(_w('roles', 'none'), style: TextStyle(color: Palette.muted))),
              Flexible(
                child: ListView(shrinkWrap: true, children: [
                  for (final r in roles)
                    Builder(builder: (_) {
                      final editable = r['editable'] == true;
                      final members = r['members'] as int? ?? 0;
                      // A long-press, editable or not: Developer Mode's ids (copy_ids.dart).
                      // Spoken: as the row inside it. Holding is only Developer Mode's.
                      return HeldIds(
                        store: store,
                        open: () => showCopySheet(context, store, {'kind': 'role', 'server': store.serverId, 'role': r['id']},
                            heading: r['name'] as String?),
                        builder: (held) => GestureDetector(onLongPress: held, child: ListTile(
                        enabled: editable,
                        leading: CircleAvatar(radius: 10, backgroundColor: roleColor(r['color'])),
                        title: roleLabel(store, r),
                        subtitle: Text(
                            Pure.serverLine('role_line', {'n': members, 'editable': editable}),
                            style: TextStyle(color: Palette.muted)),
                        trailing: editable ? const Icon(Icons.chevron_right_rounded) : const Icon(Icons.lock_outline_rounded, size: 18),
                        onTap: () => showRoleEditor(context, store, role: r),
                      )));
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
  // Core's start and swatches (the computer's too): the role as it is, or
  // the first swatch, shown apart.
  final start = (editor['start'] as Json?) ?? const {};
  final name = TextEditingController(text: start['name'] as String? ?? '');
  final emoji = TextEditingController(text: start['emoji'] as String? ?? '');
  var color = (start['color'] as int?) ?? 0;
  final colors = ((editor['colors'] as List?) ?? const []).cast<int>();
  var hoist = start['hoist'] == true;
  var mentionable = start['mentionable'] == true;
  final perms = <String>{for (final c in choices) if (c['on'] == true) c['key'] as String};
  if (!context.mounted) return;
  // A ticked chip's tick, as tall as its text.
  final tick = MediaQuery.textScalerOf(context).scale(20);
  final result = await showDialog<String>(
    context: context,
    builder: (ctx) => StatefulBuilder(
      builder: (ctx, set) => AlertDialog(
        title: Text(editing ? _w('roles', 'edit') : _w('roles', 'create')),
        content: SingleChildScrollView(
          child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
            TextField(controller: name, autofocus: !editing, decoration: InputDecoration(labelText: _w('roles', 'name'))),
            const SizedBox(height: 8),
            EmojiField(controller: emoji, store: store, label: _w('roles', 'badge')),
            const SizedBox(height: 12),
            Wrap(spacing: 8, runSpacing: 8, children: [
              for (final c in colors)
                Said(Pure.spokenColor(c), selected: c == color, onTap: () => set(() => color = c), child: InkWell(
                  onTap: () => set(() => color = c),
                  child: CircleAvatar(
                    radius: 14,
                    backgroundColor: Color(0xFF000000 | c),
                    child: c == color ? const Icon(Icons.check, size: 16, color: Colors.white) : null,
                  ),
                )),
            ]),
            SwitchListTile(
              contentPadding: EdgeInsets.zero,
              title: Text(_w('roles', 'hoist')),
              value: hoist,
              onChanged: (v) => set(() => hoist = v),
            ),
            SwitchListTile(
              contentPadding: EdgeInsets.zero,
              title: Text(_w('roles', 'mentionable')),
              subtitle: Text(Pure.serverLine('mention_note')),
              value: mentionable,
              onChanged: (v) => set(() => mentionable = v),
            ),
            Text(_w('roles', 'permissions_heading'), style: _sectionStyle),
            const SizedBox(height: 6),
            Wrap(spacing: 6, runSpacing: 4, children: [
              for (final c in choices)
                FilterChip(
                  // A chip keeps to one line and fades unless told. It counts
                  // its label's lines before taking off its padding and tick,
                  // and a tick of its own is as wide as the chip is tall.
                  showCheckmark: false,
                  avatar: perms.contains(c['key']) ? const Icon(Icons.check_rounded) : null,
                  avatarBoxConstraints: BoxConstraints.tight(Size.square(tick)),
                  label: ConstrainedBox(
                    constraints: BoxConstraints(maxWidth: math.max(tick * 4, MediaQuery.sizeOf(ctx).width - 128 - 32 - tick)),
                    child: Text(c['label'] as String, softWrap: true, maxLines: 5),
                  ),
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
              child: Text(_w('roles', 'delete_short')),
            ),
          TextButton(onPressed: () => Navigator.pop(ctx), child: Text(Pure.button('cancel'))),
          FilledButton(onPressed: () => Navigator.pop(ctx, 'save'), child: Text(editing ? Pure.button('save') : _w('overview', 'create'))),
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
  // Opened for any page of it we have (core's caps.settings): the name,
  // description and icon only with the overview's.
  final overview = store.cap('overview');
  if (!context.mounted) return;
  final ok = await showDialog<bool>(
    context: context,
    builder: (ctx) => AlertDialog(
      title: Text(Pure.appWords['server_settings'] as String),
      content: SingleChildScrollView(
        child: Column(mainAxisSize: MainAxisSize.min, children: [
          if (overview) ...[
            TextField(controller: name, decoration: InputDecoration(labelText: _w('overview', 'name'))),
            const SizedBox(height: 8),
            TextField(controller: description, minLines: 2, maxLines: 5, decoration: InputDecoration(labelText: _w('overview', 'description'))),
            const SizedBox(height: 8),
            EmojiField(controller: icon, store: store, label: _w('overview', 'icon_emoji'), helper: _w('overview', 'icon_note')),
            const SizedBox(height: 12),
          ],
          if (store.cap('audit'))
            ListTile(
              contentPadding: EdgeInsets.zero,
              leading: const Icon(Icons.history_rounded),
              title: Text(Pure.page('audit')),
              subtitle: Text(_w('overview', 'audit_line')),
              trailing: const Icon(Icons.chevron_right),
              onTap: () => showAuditLog(ctx, store),
            ),
          if (store.cap('automod'))
            ListTile(
              contentPadding: EdgeInsets.zero,
              leading: const Icon(Icons.shield_outlined),
              title: Text(Pure.page('automod')),
              subtitle: Text(_w('overview', 'automod_line')),
              trailing: const Icon(Icons.chevron_right),
              onTap: () => showAutomod(ctx, store),
            ),
          if (store.cap('rules'))
            ListTile(
              contentPadding: EdgeInsets.zero,
              leading: const Icon(Icons.rule_rounded),
              title: Text(Pure.page('rules')),
              subtitle: Text(_w('overview', 'rules_line')),
              trailing: const Icon(Icons.chevron_right),
              onTap: () => showRulesEditor(ctx, store),
            ),
          if (store.cap('onboarding'))
            ListTile(
                contentPadding: EdgeInsets.zero,
                leading: const Icon(Icons.checklist_rounded),
                title: Text(Pure.page('onboarding')),
                subtitle: Text(store.hasOnboarding
                    ? Pure.serverLine('questions', {'n': (store.onboarding!['questions'] as List).length})
                    : _w('overview', 'onboarding_line')),
                trailing: const Icon(Icons.chevron_right),
                onTap: () => showOnboardingSettings(ctx, store),
              ),
          if (store.cap('template'))
            ListTile(
              contentPadding: EdgeInsets.zero,
              leading: const Icon(Icons.copy_all_rounded),
              title: Text(Pure.page('template')),
              subtitle: Text(_w('overview', 'template_page_line')),
              trailing: const Icon(Icons.chevron_right),
              onTap: () => showTemplate(ctx, store),
            ),
          if (store.cap('invites'))
            ListTile(
              contentPadding: EdgeInsets.zero,
              leading: const Icon(Icons.link_rounded),
              title: Text(Pure.page('invites')),
              subtitle: Text(inviteModeLine(store.tree)),
              trailing: const Icon(Icons.chevron_right),
              onTap: () => showInvite(ctx, store),
            ),
          if (store.cap('join_requests'))
            ListTile(
              contentPadding: EdgeInsets.zero,
              leading: const Icon(Icons.how_to_reg_rounded),
              title: Text(Pure.page('join_requests')),
              subtitle: Text(Pure.serverLine('waiting', {'n': store.tree?['join_requests'] as int? ?? 0})),
              trailing: const Icon(Icons.chevron_right),
              onTap: () => showJoinRequests(ctx, store),
            ),
          if (store.cap('webhooks'))
            ListTile(
              contentPadding: EdgeInsets.zero,
              leading: const Icon(Icons.webhook_rounded),
              title: Text(Pure.page('webhooks')),
              subtitle: Text(_w('overview', 'webhooks_line')),
              trailing: const Icon(Icons.chevron_right),
              onTap: () => showWebhooks(ctx, store),
            ),
          ListTile(
            contentPadding: EdgeInsets.zero,
            leading: const Icon(Icons.terminal_rounded),
            title: Text(Pure.page('commands')),
            subtitle: Text(_w('overview', 'commands_line')),
            trailing: const Icon(Icons.chevron_right),
            onTap: () => showSlashCommands(ctx, store),
          ),
          if (store.cap('follows'))
            ListTile(
              contentPadding: EdgeInsets.zero,
              leading: const Icon(Icons.campaign_outlined),
              title: Text(Pure.page('follows')),
              subtitle: Text(_w('overview', 'follows_line')),
              trailing: const Icon(Icons.chevron_right),
              onTap: () => showChannelFollows(ctx, store),
            ),
          // Last, in red, as in Discord: the owner's alone.
          if (store.cap('delete'))
            DeleteServerTile(onTap: () {
              Navigator.pop(ctx, false);
              confirmDeleteServer(context, store);
            }),
        ]),
      ),
      actions: [
        if (overview) ...[
          TextButton(onPressed: () => Navigator.pop(ctx, false), child: Text(Pure.button('cancel'))),
          FilledButton(onPressed: () => Navigator.pop(ctx, true), child: Text(Pure.button('save'))),
        ] else
          TextButton(onPressed: () => Navigator.pop(ctx, false), child: Text(Pure.button('close'))),
      ],
    ),
  );
  if (ok != true || !overview) return;
  if (name.text.trim().isEmpty) {
    store.showNotice(_w('overview', 'needs_name'));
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

/// Our own nickname here (the server menu's Edit Server Profile): the form
/// member_actions gives, as from our own member sheet.
Future<void> showNickname(BuildContext context, GuildStore store) async {
  Json? form;
  try {
    form = (await store.guild.call('member_actions', {'server': store.serverId, 'member': store.me}) as Json)['nickname_form'] as Json?;
  } catch (e) {
    store.showNotice('$e');
    return;
  }
  if (!context.mounted) return;
  await _nickname(context, store, store.me, form);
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
              _sheetTitle(Pure.page('bans')),
              if (snap.connectionState != ConnectionState.done)
                const Padding(padding: EdgeInsets.all(24), child: Center(child: CircularProgressIndicator()))
              else if (snap.hasError)
                Padding(padding: const EdgeInsets.all(24), child: Text('${snap.error}', style: TextStyle(color: Palette.danger)))
              else ...[
                Padding(
                  padding: const EdgeInsets.fromLTRB(16, 0, 16, 8),
                  child: Text(_w('people', 'bans_note'), style: TextStyle(color: Palette.muted)),
                ),
                if (bans.isEmpty)
                  Padding(
                    padding: const EdgeInsets.fromLTRB(16, 8, 16, 24),
                    child: Text(_w('people', 'no_bans'), style: TextStyle(color: Palette.muted)),
                  ),
              ],
              Flexible(
                child: ListView(shrinkWrap: true, children: [
                  for (final b in bans)
                    ListTile(
                      leading: PersonAvatar(store: store, name: b['name'] as String? ?? '', seed: b['aci'] as String, radius: 20),
                      title: EmojiText(b['name'] as String? ?? '', store: store),
                      trailing: OutlinedButton(
                        onPressed: busy.contains(b['aci'])
                            ? null
                            : () async {
                                final aci = b['aci'] as String;
                                // Core's question, the desktop's too.
                                if (!await confirmAsk(context, store, Pure.unbanConfirm(b['name'] as String? ?? ''))) return;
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
                            : Text(_w('people', 'unban')),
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
              Expanded(child: _sheetTitle(Pure.serverLine('emoji_heading', {'n': store.emoji.length}))),
              Padding(
                padding: const EdgeInsets.only(right: 12, top: 8),
                child: Tooltip(
                  message: canUpload ? _w('emoji', 'upload_tip') : _w('emoji', 'cant_upload'),
                  child: FilledButton.icon(
                    onPressed: canUpload ? () => uploadEmoji(context, store) : null,
                    icon: const Icon(Icons.upload_rounded, size: 18),
                    label: Text(_w('emoji', 'upload')),
                  ),
                ),
              ),
            ]),
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 0, 16, 8),
              child: Text(_w('emoji', 'note'), style: TextStyle(color: Palette.muted)),
            ),
            if (store.emoji.isEmpty)
              Padding(padding: const EdgeInsets.all(24), child: Text(_w('emoji', 'none'), style: TextStyle(color: Palette.muted))),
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
                          child: Text(_w('emoji', 'animated'), style: TextStyle(fontSize: 10, fontWeight: FontWeight.w700, color: Palette.muted)),
                        ),
                      Flexible(child: Text(_w('emoji', 'signal_shows'), style: TextStyle(color: Palette.muted))),
                      const SizedBox(width: 4),
                      EmojiGlyph(e['fallback'] as String? ?? '', store: store, size: 16),
                    ]),
                    trailing: IconButton(
                      tooltip: Pure.spokenDoes('remove_emoji', e['name'] as String? ?? ''),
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
      store.showNotice(_w('emoji', 'no_gifs'));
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
    store.showNotice(file == null ? '$e' : Pure.serverLine('emoji_unusable', {'why': '$e'}));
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
            ? _w('emoji', 'name_rule')
            : taken.contains(n)
                ? Pure.serverLine('emoji_taken', {'name': n})
                : null;
        return AlertDialog(
          title: Text(_w('emoji', 'upload')),
          content: SingleChildScrollView(
            child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
              Center(
                child: Container(
                  padding: const EdgeInsets.all(10),
                  decoration: BoxDecoration(color: Palette.rail, borderRadius: BorderRadius.circular(12)),
                  child: Image(image: filling(MemoryImage(png), 72, context), width: 72, height: 72),
                ),
              ),
              if (animated)
                Padding(
                  padding: const EdgeInsets.only(top: 6),
                  child: Center(child: Text(_w('emoji', 'animated'), style: TextStyle(fontSize: 12, color: Palette.muted))),
                ),
              const SizedBox(height: 12),
              TextField(
                controller: name,
                autofocus: true,
                onChanged: (_) => set(() {}),
                decoration: InputDecoration(labelText: _w('emoji', 'name'), prefixText: ':', suffixText: ':', errorText: problem),
              ),
              const SizedBox(height: 12),
              Row(children: [
                Expanded(
                  child: Text(_w('emoji', 'signal_shows'), style: TextStyle(color: Palette.muted)),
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
            TextButton(onPressed: () => Navigator.pop(ctx, false), child: Text(Pure.button('cancel'))),
            FilledButton(onPressed: problem == null ? () => Navigator.pop(ctx, true) : null, child: Text(_w('emoji', 'upload_go'))),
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
            _sheetTitle(Pure.menuWords['transfer_ownership'] as String),
            Flexible(
              child: ListView(shrinkWrap: true, children: [
                for (final m in people)
                  ListTile(
                    leading: PersonAvatar(
                        store: store, name: m['name'] as String? ?? '', seed: m['aci'] as String, radius: 20, color: roleColor(m['color'])),
                    title: EmojiText(m['name'] as String, store: store),
                    // Core's words for their app (the member list's client_line).
                    subtitle: Text(m['client_line'] as String? ?? '', style: TextStyle(color: Palette.muted)),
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
      context, store, Pure.transferOwnershipConfirm(target['name'] as String? ?? '', store.tree?['name'] as String? ?? ''))) {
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

  /// The box for a name: the link's part is out of the way while it's typed
  /// in, and stays for the vanity name's own box.
  late final _typing = FocusNode()..addListener(() => setState(() {}));

  @override
  void dispose() {
    _typing.dispose();
    super.dispose();
  }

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
          // One scroll for all of it: the link's part alone can be taller
          // than a small phone (large text, long words), and the contacts
          // under it had no room left.
          child: CustomScrollView(shrinkWrap: true, slivers: [
            SliverToBoxAdapter(
              child: Column(mainAxisSize: MainAxisSize.min, children: [
                Padding(
                  padding: const EdgeInsets.all(16),
                  child: Text(Pure.appWords['invite_people'] as String, style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
                ),
                // Out of the way while typing a name.
                if (keyboard == 0 || !_typing.hasFocus) ...[InviteLinkPanel(store: store), const Divider()],
                Padding(
                  padding: const EdgeInsets.fromLTRB(16, 4, 16, 0),
                  child: Align(
                    alignment: Alignment.centerLeft,
                    child: Text(_w('invites', 'contacts_heading'), style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
                  ),
                ),
                if (widget.candidates.isEmpty)
                  Padding(
                      padding: const EdgeInsets.all(24),
                      child: Text(_w('invites', 'all_here'), style: TextStyle(color: Palette.muted)))
                else
                  Padding(
                    padding: const EdgeInsets.fromLTRB(16, 8, 16, 4),
                    child: TextField(
                      focusNode: _typing,
                      onChanged: _search,
                      decoration: InputDecoration(
                          hintText: _w('invites', 'search'),
                          prefixIcon: const Icon(Icons.search_rounded),
                          isDense: true,
                          border: const OutlineInputBorder()),
                    ),
                  ),
                if (widget.candidates.isNotEmpty && shown.isEmpty)
                  Padding(padding: const EdgeInsets.all(24), child: Text(_w('invites', 'no_match'), style: TextStyle(color: Palette.muted))),
              ]),
            ),
            SliverList.builder(
              itemCount: shown.length,
              itemBuilder: (ctx, i) {
                final c = shown[i];
                return ListTile(
                  leading: PersonAvatar(store: store, name: c['name'] as String? ?? '', seed: c['aci'] as String, radius: 20),
                  title: EmojiText(c['label'] as String, store: store, ours: true),
                  // The number tells apart people with the same name.
                  subtitle: Text(c['number'] as String? ?? _w('invites', 'adds_everywhere'), maxLines: 3, overflow: TextOverflow.ellipsis),
                  trailing: const Icon(Icons.person_add_alt_1_rounded),
                  onTap: () {
                    Navigator.pop(context);
                    store.invite(store.serverId!, c['aci'] as String);
                  },
                );
              },
            ),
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
  final can = await personActions(store, aci);
  final name = m['name'] as String;
  final until = m['timed_out_until'] as int?;
  // Core's words and check: null once it's over.
  final timedOutLine = until == null ? null : Pure.timedOutLine(until);
  final timedOut = timedOutLine != null;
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
    // Taller than some phones: not up under the clock.
    useSafeArea: true,
    builder: (ctx) => SafeArea(
      child: StatefulBuilder(
        builder: (ctx, set) => SingleChildScrollView(
          padding: const EdgeInsets.all(16),
          child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
            Row(children: [
              // Their photo, full size, on a tap (as the profile card's).
              Said(Pure.spoken('show_picture'), onTap: () => viewAvatar(ctx, store, aci, name), child: GestureDetector(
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
              )),
              const SizedBox(width: 12),
              Expanded(
                child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                  EmojiText(m['name'] as String,
                      store: store, style: TextStyle(fontSize: 20, fontWeight: FontWeight.w800, color: Palette.header)),
                  Text(
                      Pure.facts([Pure.presenceLabel(m['presence'] as String?), m['client_line'] as String?]),
                      style: TextStyle(color: Palette.muted)),
                  if (timedOut)
                    Row(children: [
                      Icon(Icons.timer_off_outlined, size: 14, color: Palette.danger),
                      const SizedBox(width: 4),
                      Flexible(
                          child:
                              Text(timedOutLine, style: TextStyle(fontSize: 12.5, color: Palette.danger))),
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
              Text(_w('people', 'about'), style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
              const SizedBox(height: 2),
              EmojiText(about, store: store, style: TextStyle(color: Palette.text)),
            ],
            // Opening one closes the sheet; the trays reset for the new chat.
            if (!self) ...[const SizedBox(height: 10), inCommonFor(store, aci, sheet: ctx)],
            if (!self) ...[
              const SizedBox(height: 12),
              _pair(
                FilledButton.icon(
                  onPressed: () {
                    Navigator.pop(ctx);
                    Navigator.of(context).maybePop();
                    store.openDm(aci);
                  },
                  icon: const Icon(Icons.chat_bubble_rounded, size: 18),
                  label: Text(Pure.menuWords['message'] as String),
                ),
                OutlinedButton.icon(
                  onPressed: () {
                    Navigator.pop(ctx);
                    showSafetyNumber(context, store, aci, name);
                  },
                  icon: const Icon(Icons.verified_user_outlined, size: 18),
                  label: Text(Pure.dmWords['view_safety_number'] as String),
                ),
              ),
            ],
            if (roles.isNotEmpty) ...[
              const SizedBox(height: 16),
              Text(_w('roles', 'heading'), style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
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
            // Core's rows for them (person_menu.dart).
            ...personTiles(context, ctx, store, can, m),
            // Developer Mode's ids (copy_ids.dart).
            CopyTiles(store: store, target: {'kind': 'user', 'aci': aci}),
          ]),
        ),
      ),
    ),
  );
}

/// Two buttons side by side, [wide] with the room left over; one over the
/// other where that's too little (a small phone, large text): it had none.
Widget _pair(Widget wide, Widget other) => LayoutBuilder(
      builder: (context, box) => box.maxWidth < MediaQuery.textScalerOf(context).scale(14) * 23
          ? Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [wide, const SizedBox(height: 4), other])
          : Row(children: [Expanded(child: wide), const SizedBox(width: 8), other]),
    );

/// One of a person's rows that moderate them (person_menu.dart): [row],
/// with [can]'s questions; null for one this app doesn't know.
Widget? moderationTile(BuildContext context, BuildContext sheet, GuildStore store, Json m, Json can, Json row) {
  final aci = m['aci'] as String;
  final key = row['key'] as String;
  final red = row['danger'] == true ? Palette.danger : null;
  ListTile tile(IconData icon, String? under, VoidCallback onTap) => ListTile(
        leading: Icon(icon, color: red),
        title: EmojiText(row['label'] as String, store: store, ours: true, style: TextStyle(color: red)),
        subtitle: under == null ? null : Text(under),
        onTap: onTap,
      );
  void then(void Function() open) {
    Navigator.pop(sheet);
    open();
  }

  // Kick and Ban ask first; the change carries the reason typed.
  Future<void> remove(String why) =>
      store.run(() => store.guild.call(key, {'server': store.serverId, 'member': aci, if (why.isNotEmpty) 'reason': why}));
  return switch (key) {
    'nickname' => tile(Icons.badge_rounded, aci == store.me ? null : _w('people', 'nickname_note'),
        () => then(() => _nickname(context, store, aci, can['nickname_form'] as Json?))),
    'transfer' => tile(Icons.workspace_premium_rounded, null, () => then(() => showTransferOwnership(context, store, to: m))),
    'untimeout' => tile(Icons.timer_outlined, null, () => then(() => store.timeoutMember(aci, null))),
    'timeout' => tile(Icons.timer_off_outlined, _w('people', 'time_out_note'),
        () => then(() => _timeout(context, store, m, can['timeout_reason'] as Json?))),
    'kick' => tile(Icons.logout_rounded, _w('people', 'kick_note'),
        () => _confirmed(context, sheet, store, can['kick_confirm'] as Json?, remove)),
    'ban' => tile(Icons.block_rounded, null, () => _confirmed(context, sheet, store, can['ban_confirm'] as Json?, remove)),
    _ => null,
  };
}

/// Kick or Ban from a member's sheet: close it, ask first (the question
/// and its optional reason come with the member's actions), then do it
/// with what was typed.
Future<void> _confirmed(BuildContext context, BuildContext sheet, GuildStore store, Json? ask, Future<void> Function(String why) act) async {
  Navigator.pop(sheet);
  if (ask == null) return;
  final why = await confirmModeration(context, store, ask);
  if (why != null) await act(why);
}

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
              child: EmojiText(Pure.serverLine('time_out_title', {'name': m['name'] as String? ?? ''}),
                  store: store, style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
            ),
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 0, 16, 8),
              child: Text(_w('people', 'time_out_intro'),
                  style: TextStyle(color: Palette.muted)),
            ),
            if (field != null) Padding(padding: const EdgeInsets.fromLTRB(16, 0, 16, 4), child: reasonBox(why, field)),
            // Core's lengths (Pure.timeoutChoices), the desktop's too.
            for (final c in Pure.timeoutChoices())
              ListTile(
                  dense: true,
                  leading: const Icon(Icons.timer_outlined),
                  title: Text(c['label'] as String),
                  onTap: () => Navigator.pop(ctx, Duration(seconds: c['secs'] as int))),
          ]),
        ),
      ),
    ),
  );
  if (d != null) await store.timeoutMember(m['aci'] as String, DateTime.now().add(d), reason: why.text);
}

/// The nickname form for [aci] (ours too), drawing [form]
/// (member_actions' nickname_form): its words, their
/// nickname alone in the box, and their Signal name as its placeholder; an
/// empty box shows that again.
Future<void> _nickname(BuildContext context, GuildStore store, String aci, Json? form) async {
  if (form == null) return;
  final current = form['current'] as String? ?? '';
  final c = TextEditingController(text: current);
  final v = await showDialog<String>(
    context: context,
    builder: (ctx) => AlertDialog(
      scrollable: true,
      title: Text(form['title'] as String? ?? ''),
      content: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
        EmojiText(form['body'] as String? ?? '', store: store, style: TextStyle(color: Palette.muted)),
        const SizedBox(height: 12),
        TextField(
          key: const ValueKey('nickname-field'),
          controller: c,
          autofocus: true,
          maxLength: Pure.limits['nickname'] as int,
          decoration: InputDecoration(
              labelText: form['label'] as String?, hintText: form['placeholder'] as String?, helperText: form['hint'] as String?, helperMaxLines: 2),
          onSubmitted: (v) => Navigator.pop(ctx, v),
        ),
      ]),
      actions: [
        TextButton(onPressed: () => Navigator.pop(ctx), child: Text(Pure.button('cancel'))),
        FilledButton(onPressed: () => Navigator.pop(ctx, c.text), child: Text(Pure.button('save'))),
      ],
    ),
  );
  if (v == null || v.trim() == current) return;
  final value = v.trim().isEmpty ? null : v.trim();
  if (aci == store.me) {
    await store.run(() => store.guild.call('set_nickname', {'server': store.serverId, 'nickname': value}));
  } else {
    await store.setMemberNickname(aci, value);
  }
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

          // Its label and its emoji, once: the field draws both.
          Widget once(Widget child) => ExcludeSemantics(child: child);
          return Semantics(
            button: true,
            label: text.isEmpty ? label : '$label: $text',
            child: InkWell(
              onTap: pick,
              borderRadius: BorderRadius.circular(8),
              child: InputDecorator(
                isEmpty: text.isEmpty,
                decoration: InputDecoration(
                  // Lifted over a picked emoji, it has one line there.
                  label: once(Text(label, maxLines: text.isEmpty ? 2 : 1, overflow: TextOverflow.ellipsis)),
                  helperText: helper,
                  helperMaxLines: 5,
                  suffixIcon: Row(mainAxisSize: MainAxisSize.min, children: [
                    if (text.isNotEmpty) IconButton(tooltip: _w('people', 'clear'), icon: const Icon(Icons.close), onPressed: controller.clear),
                    IconButton(tooltip: _w('people', 'pick_emoji'), icon: const Icon(Icons.emoji_emotions_outlined), onPressed: pick),
                  ]),
                ),
                child: text.isEmpty
                    ? const SizedBox(height: 24)
                    : Align(
                        alignment: Alignment.centerLeft,
                        child: once(EmojiText(text, store: store, style: const TextStyle(fontSize: 22))),
                      ),
              ),
            ),
          );
        },
      );
}
