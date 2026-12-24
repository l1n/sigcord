// A plain Signal group's settings, as Signal's own apps have them (see
// DESIGN.md, Plain Signal groups): Invite people, Copy group link and
// Group settings in the chat's menu (long-press, or the header's ⋮), and
// the settings screen with its people, link, requests, permissions,
// details, photo and Leave. Everything comes from core's plain_group view:
// what we may do, its words, and the questions before the hard-to-undo
// ones.

import 'dart:async';
import 'dart:convert';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'attachments.dart' show NativeFiles;
import 'copied.dart';
import 'mod_reason.dart' show confirmAsk;
import 'native.dart' show NativeError;
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

/// The group's settings, from core (null: not a plain group, or not ours).
Future<Json?> plainGroupView(GuildStore store, String group) async {
  try {
    return await store.guild.call('plain_group', {'group': group}) as Json?;
  } catch (_) {
    return null;
  }
}

/// Copy the group's link; if it's off or not ours, the refusal from core.
Future<void> copyGroupLink(GuildStore store, String group) => store.run(() async {
      final url = await store.guild.call('group_link', {'group': group}) as String;
      // Said where the system doesn't say it (copied.dart).
      await copyText(url, 'Group link copied.', store.showNotice, what: Copying.link);
    });

Future<void> showGroupSettings(BuildContext context, GuildStore store, String group) =>
    Navigator.of(context).push(MaterialPageRoute<void>(builder: (_) => GroupSettingsScreen(store: store, group: group)));

Future<void> showAddPeople(BuildContext context, GuildStore store, String group) =>
    Navigator.of(context).push(MaterialPageRoute<void>(builder: (_) => AddPeopleScreen(store: store, group: group)));

/// The chat menu's own rows for a plain group: nothing for anything else.
class PlainGroupTiles extends StatefulWidget {
  const PlainGroupTiles({super.key, required this.store, required this.group, required this.sheet});
  final GuildStore store;
  final String group;

  /// The menu's sheet, closed before a row opens something.
  final BuildContext sheet;
  @override
  State<PlainGroupTiles> createState() => _PlainGroupTilesState();
}

class _PlainGroupTilesState extends State<PlainGroupTiles> {
  Json? view;

  @override
  void initState() {
    super.initState();
    plainGroupView(widget.store, widget.group).then((v) {
      if (mounted) setState(() => view = v);
    });
  }

  @override
  Widget build(BuildContext context) {
    final v = view;
    if (v == null) return const SizedBox.shrink();
    final powers = (v['powers'] as Json?) ?? const {};
    final link = (v['link'] as Json?) ?? const {};
    final store = widget.store;
    // The chat's context, which outlives the sheet.
    final outer = Navigator.of(widget.sheet).context;
    return Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      if (powers['add'] == true)
        ListTile(
          key: const ValueKey('group-invite'),
          leading: const Icon(Icons.person_add_alt_1_outlined),
          title: Text(Pure.plainGroupWords['invite_people'] as String),
          onTap: () {
            Navigator.pop(widget.sheet);
            showAddPeople(outer, store, widget.group);
          },
        ),
      if (link['on'] == true && (link['url'] as String? ?? '').isNotEmpty)
        ListTile(
          key: const ValueKey('group-copy-link'),
          leading: const Icon(Icons.link_rounded),
          title: Text(Pure.plainGroupWords['copy_group_link'] as String),
          onTap: () {
            Navigator.pop(widget.sheet);
            copyGroupLink(store, widget.group);
          },
        ),
      ListTile(
        key: const ValueKey('group-settings'),
        leading: const Icon(Icons.settings_outlined),
        title: Text(Pure.plainGroupWords['group_settings'] as String),
        onTap: () {
          Navigator.pop(widget.sheet);
          showGroupSettings(outer, store, widget.group);
        },
      ),
    ]);
  }
}

/// A plain group's settings, read again from core whenever the store
/// changes (someone else's change shows at once).
class GroupSettingsScreen extends StatefulWidget {
  const GroupSettingsScreen({super.key, required this.store, required this.group});
  final GuildStore store;
  final String group;
  @override
  State<GroupSettingsScreen> createState() => _GroupSettingsScreenState();
}

class _GroupSettingsScreenState extends State<GroupSettingsScreen> {
  GuildStore get store => widget.store;
  Json? view;
  bool gone = false;
  Uint8List? photo;
  String? photoKey;
  int _ask = 0;

  @override
  void initState() {
    super.initState();
    store.addListener(_reload);
    _reload();
  }

  @override
  void dispose() {
    store.removeListener(_reload);
    super.dispose();
  }

  Future<void> _reload() async {
    final ask = ++_ask;
    final v = await plainGroupView(store, widget.group);
    if (!mounted || ask != _ask) return;
    setState(() {
      view = v;
      gone = v == null;
    });
    final key = v?['photo'] as String? ?? '';
    if (key != photoKey) {
      photoKey = key;
      photo = null;
      if (key.isNotEmpty) {
        try {
          final b = await store.guild.call('group_photo', {'group': widget.group}) as String?;
          if (mounted && b != null && photoKey == key) setState(() => photo = base64Decode(b));
        } catch (_) {}
      }
    }
  }

  /// A change; a refusal from core shows as the app's notice.
  Future<void> _do(String method, [Json extra = const {}]) async {
    await store.run(() => store.guild.call(method, {'group': widget.group, ...extra}));
    await _reload();
  }

  Future<void> _askThen(Json? q, String method, Json extra) async {
    if (q == null || !await confirmAsk(context, store, q)) return;
    await _do(method, extra);
  }

  Future<void> _editDetails(Json v) async {
    final name = TextEditingController(text: v['title'] as String? ?? '');
    final about = TextEditingController(text: v['description'] as String? ?? '');
    final ok = await showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: const Text('Edit group'),
        content: Column(mainAxisSize: MainAxisSize.min, children: [
          TextField(key: const ValueKey('group-name'), controller: name, decoration: const InputDecoration(labelText: 'Group name')),
          TextField(
              key: const ValueKey('group-description'),
              controller: about,
              maxLines: 3,
              minLines: 1,
              decoration: const InputDecoration(labelText: 'Description')),
        ]),
        actions: [
          TextButton(onPressed: () => Navigator.pop(ctx, false), child: const Text('Cancel')),
          TextButton(key: const ValueKey('group-save'), onPressed: () => Navigator.pop(ctx, true), child: const Text('Save')),
        ],
      ),
    );
    if (ok == true) await _do('edit_group_details', {'title': name.text, 'description': about.text});
  }

  Future<void> _pickPhoto() async {
    final path = (await NativeFiles.pick(images: true))?.path;
    if (path != null) await _do('set_group_photo', {'path': path});
  }

  Future<void> _permission(Json p) async {
    final picked = await showModalBottomSheet<String>(
      context: context,
      builder: (ctx) => SafeArea(
        child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 16, 16, 4),
            child: Text(p['title'] as String? ?? '', style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
          ),
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 0, 16, 8),
            child: Text(p['description'] as String? ?? '', style: TextStyle(color: Palette.muted)),
          ),
          // Core's answers, in Signal's words (the computer's too).
          for (final c in ((p['choices'] as List?) ?? const []).cast<Json>())
            ListTile(
              key: ValueKey('perm-${c['value']}'),
              leading: Icon(c['on'] == true ? Icons.radio_button_checked : Icons.radio_button_off, color: Palette.accent),
              title: Text(c['label'] as String),
              onTap: () => Navigator.pop(ctx, c['value'] as String),
            ),
        ]),
      ),
    );
    if (picked != null && picked != p['value']) await _do('set_group_permission', {'permission': p['key'], 'who': picked});
  }

  Future<void> _personSheet(Json m) async {
    await showModalBottomSheet<void>(
      context: context,
      builder: (ctx) => SafeArea(
        child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 16, 16, 8),
            child: Text(m['name'] as String? ?? '', style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
          ),
          if (m['can_make_admin'] == true)
            ListTile(
              key: const ValueKey('member-make-admin'),
              leading: const Icon(Icons.shield_outlined),
              title: const Text('Make admin'),
              onTap: () {
                Navigator.pop(ctx);
                _do('set_group_admin', {'member': m['aci'], 'on': true});
              },
            ),
          if (m['can_remove_admin'] == true)
            ListTile(
              key: const ValueKey('member-remove-admin'),
              leading: const Icon(Icons.remove_moderator_outlined),
              title: const Text('Remove as admin'),
              onTap: () {
                Navigator.pop(ctx);
                _askThen(m['remove_admin'] as Json?, 'set_group_admin', {'member': m['aci'], 'on': false});
              },
            ),
          if (m['can_remove'] == true)
            ListTile(
              key: const ValueKey('member-remove'),
              leading: Icon(Icons.person_remove_outlined, color: Palette.danger),
              title: Text('Remove from group', style: TextStyle(color: Palette.danger)),
              onTap: () {
                Navigator.pop(ctx);
                _askThen(m['remove'] as Json?, 'remove_from_group', {'member': m['aci']});
              },
            ),
        ]),
      ),
    );
  }

  Widget _section(String title) => Padding(
        padding: const EdgeInsets.fromLTRB(16, 20, 16, 4),
        child: Text(title, style: TextStyle(fontSize: 12, fontWeight: FontWeight.w800, color: Palette.muted, letterSpacing: 0.4)),
      );

  Widget _person(Json m, {String? tag, Widget? trailing}) {
    final name = m['name'] as String? ?? '';
    final acts = m['can_make_admin'] == true || m['can_remove_admin'] == true || m['can_remove'] == true;
    final tags = [if (m['me'] == true) 'You', if (m['admin'] == true) 'Admin', if (tag != null) tag];
    return ListTile(
      key: ValueKey('person-${m['aci']}'),
      leading: CircleAvatar(
        radius: 18,
        backgroundColor: avatarColor(m['aci'] as String? ?? name),
        child: Text(name.isEmpty ? '?' : name.characters.first.toUpperCase(), style: const TextStyle(color: Colors.white)),
      ),
      title: Text(name, maxLines: 1, overflow: TextOverflow.ellipsis),
      subtitle: tags.isEmpty ? null : Text(tags.join(' · '), style: TextStyle(color: Palette.muted, fontSize: 12.5)),
      trailing: trailing,
      onTap: trailing == null && acts ? () => _personSheet(m) : null,
    );
  }

  @override
  Widget build(BuildContext context) {
    final v = view;
    if (v == null) {
      return Scaffold(
        appBar: AppBar(title: Text(Pure.plainGroupWords['group_settings'] as String)),
        body: Center(child: gone ? Text("You're no longer in this group.", style: TextStyle(color: Palette.muted)) : const CircularProgressIndicator()),
      );
    }
    final powers = (v['powers'] as Json?) ?? const {};
    final link = (v['link'] as Json?) ?? const {};
    final title = v['title'] as String? ?? '';
    final members = ((v['members'] as List?) ?? const []).cast<Json>();
    final invited = ((v['invited'] as List?) ?? const []).cast<Json>();
    final requesting = ((v['requesting'] as List?) ?? const []).cast<Json>();
    final perms = ((v['permissions'] as List?) ?? const []).cast<Json>();
    final leaveFirst = v['leave_first'] as String? ?? '';
    final url = link['url'] as String? ?? '';
    final pic = photo;
    return Scaffold(
      appBar: AppBar(title: Text(Pure.plainGroupWords['group_settings'] as String)),
      body: ListView(key: const ValueKey('group-settings-list'), children: [
        const SizedBox(height: 16),
        Center(
          child: CircleAvatar(
            radius: 44,
            backgroundColor: avatarColor(widget.group),
            backgroundImage: pic == null ? null : MemoryImage(pic),
            child: pic != null
                ? null
                : Text(title.isEmpty ? '?' : title.characters.first.toUpperCase(), style: const TextStyle(fontSize: 32, color: Colors.white)),
          ),
        ),
        const SizedBox(height: 12),
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 16),
          child: Text(title, textAlign: TextAlign.center, style: TextStyle(fontSize: 22, fontWeight: FontWeight.w800, color: Palette.header)),
        ),
        if ((v['description'] as String? ?? '').isNotEmpty)
          Padding(
            padding: const EdgeInsets.fromLTRB(24, 6, 24, 0),
            child: Text(v['description'] as String, textAlign: TextAlign.center, style: TextStyle(color: Palette.text)),
          ),
        Padding(
          padding: const EdgeInsets.only(top: 4),
          child: Text(v['member_line'] as String? ?? '', textAlign: TextAlign.center, style: TextStyle(color: Palette.muted)),
        ),
        if (powers['edit_details'] == true)
          Padding(
            padding: const EdgeInsets.only(top: 8),
            child: Wrap(alignment: WrapAlignment.center, spacing: 8, children: [
              OutlinedButton.icon(
                  key: const ValueKey('group-edit'), onPressed: () => _editDetails(v), icon: const Icon(Icons.edit_outlined), label: const Text('Edit')),
              OutlinedButton.icon(
                  key: const ValueKey('group-photo'), onPressed: _pickPhoto, icon: const Icon(Icons.photo_camera_outlined), label: const Text('Photo')),
              if ((v['photo'] as String? ?? '').isNotEmpty)
                TextButton(key: const ValueKey('group-photo-remove'), onPressed: () => _do('set_group_photo', const {}), child: const Text('Remove photo')),
            ]),
          ),
        _section('MEMBERS'),
        if (powers['add'] == true)
          ListTile(
            key: const ValueKey('group-add-people'),
            leading: CircleAvatar(radius: 18, backgroundColor: Palette.accent, child: Icon(Icons.person_add_alt_1, color: Palette.onAccent, size: 20)),
            title: const Text('Add people'),
            onTap: () => showAddPeople(context, store, widget.group),
          ),
        for (final m in members) _person(m),
        for (final m in invited)
          _person(m,
              tag: 'Invited',
              trailing: m['can_remove'] == true
                  ? TextButton(onPressed: () => _askThen(m['remove'] as Json?, 'remove_from_group', {'member': m['aci']}), child: const Text('Cancel invite'))
                  : null),
        if (requesting.isNotEmpty) _section('REQUESTS TO JOIN'),
        for (final m in requesting)
          _person(m,
              trailing: Row(mainAxisSize: MainAxisSize.min, children: [
                TextButton(
                    key: ValueKey('deny-${m['aci']}'),
                    onPressed: () => _do('answer_group_request', {'member': m['aci'], 'approve': false}),
                    child: const Text('Deny')),
                FilledButton(
                    key: ValueKey('approve-${m['aci']}'),
                    onPressed: () => _do('answer_group_request', {'member': m['aci'], 'approve': true}),
                    child: const Text('Approve')),
              ])),
        _section('GROUP LINK'),
        if (link['can_change'] == true) ...[
          SwitchListTile(
            key: const ValueKey('group-link-on'),
            title: const Text('Group link'),
            subtitle: Text(link['line'] as String? ?? ''),
            value: link['on'] == true,
            onChanged: (on) => _do('set_group_link', {'on': on}),
          ),
          if (link['on'] == true)
            SwitchListTile(
              key: const ValueKey('group-link-approval'),
              title: const Text('Approve new members'),
              subtitle: const Text('An admin lets in people who join by the link'),
              value: link['approval'] == true,
              onChanged: (on) => _do('set_group_link_approval', {'on': on}),
            ),
        ] else
          ListTile(title: const Text('Group link'), subtitle: Text(link['line'] as String? ?? '')),
        if (link['on'] == true && url.isNotEmpty) ...[
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 16),
            child: SelectableText(url, style: TextStyle(color: Palette.muted, fontSize: 12.5)),
          ),
          Padding(
            padding: const EdgeInsets.fromLTRB(8, 4, 8, 0),
            child: Wrap(spacing: 4, children: [
              TextButton.icon(
                  key: const ValueKey('group-link-copy'),
                  onPressed: () => copyGroupLink(store, widget.group),
                  icon: const Icon(Icons.copy_rounded),
                  label: const Text('Copy')),
              TextButton.icon(
                  key: const ValueKey('group-link-share'),
                  onPressed: () => NativeFiles.shareText(url),
                  icon: const Icon(Icons.share_outlined),
                  label: const Text('Share')),
              if (link['can_change'] == true)
                TextButton.icon(
                    key: const ValueKey('group-link-reset'),
                    onPressed: () => _askThen(link['reset'] as Json?, 'reset_group_link', const {}),
                    icon: const Icon(Icons.refresh_rounded),
                    label: const Text('Reset link')),
            ]),
          ),
        ],
        _section('PERMISSIONS'),
        for (final p in perms)
          ListTile(
            key: ValueKey('perm-row-${p['key']}'),
            title: Text(p['title'] as String? ?? ''),
            subtitle: Text(p['description'] as String? ?? '', style: TextStyle(color: Palette.muted, fontSize: 12.5)),
            trailing: Text(p['label'] as String? ?? '', style: TextStyle(color: Palette.text)),
            onTap: p['can_change'] == true ? () => _permission(p) : null,
          ),
        const Divider(),
        ListTile(
          key: const ValueKey('group-leave'),
          enabled: leaveFirst.isEmpty,
          leading: Icon(Icons.logout_rounded, color: Palette.danger),
          title: Text('Leave group', style: TextStyle(color: Palette.danger)),
          subtitle: leaveFirst.isEmpty ? null : Text(leaveFirst),
          onTap: () async {
            if (!await confirmAsk(context, store, v['leave'] as Json)) return;
            await store.run(() => store.guild.call('leave_plain_group', {'group': widget.group}));
            if (context.mounted) Navigator.of(context).pop();
          },
        ),
        const SizedBox(height: 24),
      ]),
    );
  }
}

/// Add people: contacts not in the group, asked of core as the search
/// changes; each added at once, with the notice from core.
class AddPeopleScreen extends StatefulWidget {
  const AddPeopleScreen({super.key, required this.store, required this.group});
  final GuildStore store;
  final String group;
  @override
  State<AddPeopleScreen> createState() => _AddPeopleScreenState();
}

class _AddPeopleScreenState extends State<AddPeopleScreen> {
  GuildStore get store => widget.store;
  final query = TextEditingController();
  List<Json>? found;
  final added = <String>{};
  int _ask = 0;
  Timer? _debounce;

  @override
  void initState() {
    super.initState();
    _load();
  }

  @override
  void dispose() {
    _debounce?.cancel();
    query.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    final ask = ++_ask;
    try {
      final l = ((await store.guild.call('plain_group_candidates', {'group': widget.group, 'query': query.text})) as List).cast<Json>();
      if (mounted && ask == _ask) setState(() => found = l);
    } on NativeError catch (e) {
      store.showNotice(e.text ?? e.message);
    }
  }

  Future<void> _add(Json c) async {
    setState(() => added.add(c['aci'] as String));
    try {
      final notice = await store.guild.call('add_to_group', {
        'group': widget.group,
        'members': [c['aci']]
      }) as String?;
      if (notice != null && mounted) ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(notice)));
    } on NativeError catch (e) {
      if (mounted) setState(() => added.remove(c['aci']));
      if (mounted) ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(e.text ?? e.message)));
    }
  }

  @override
  Widget build(BuildContext context) {
    final list = found;
    return Scaffold(
      appBar: AppBar(title: const Text('Add people')),
      body: Column(children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 8, 16, 4),
          child: TextField(
            key: const ValueKey('add-people-search'),
            controller: query,
            decoration: const InputDecoration(prefixIcon: Icon(Icons.search_rounded), hintText: 'Search contacts'),
            onChanged: (_) {
              _debounce?.cancel();
              _debounce = Timer(const Duration(milliseconds: 250), _load);
            },
          ),
        ),
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 4),
          child: Text("Signal adds them at once, or invites them if it can't yet.", style: TextStyle(color: Palette.muted, fontSize: 12.5)),
        ),
        Expanded(
          child: list == null
              ? const Center(child: CircularProgressIndicator())
              : list.isEmpty
                  ? Center(
                      child: Text(query.text.trim().isEmpty ? 'Everyone you know is already here.' : 'No one matches.', style: TextStyle(color: Palette.muted)))
                  : ListView(children: [
                      for (final c in list)
                        ListTile(
                          key: ValueKey('candidate-${c['aci']}'),
                          leading: CircleAvatar(
                            radius: 18,
                            backgroundColor: avatarColor(c['aci'] as String? ?? ''),
                            child: Text((c['label'] as String? ?? '?').isEmpty ? '?' : (c['label'] as String).characters.first.toUpperCase(),
                                style: const TextStyle(color: Colors.white)),
                          ),
                          title: Text(c['label'] as String? ?? ''),
                          subtitle: c['number'] == null ? null : Text(c['number'] as String),
                          trailing: added.contains(c['aci'])
                              ? Text('Added', style: TextStyle(color: Palette.accent))
                              : FilledButton(key: ValueKey('add-${c['aci']}'), onPressed: () => _add(c), child: const Text('Add')),
                        ),
                    ]),
        ),
      ]),
    );
  }
}
