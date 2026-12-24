// A channel's permission overrides: for everyone, a role or a member,
// allow, inherit or deny the channel-scoped permissions (sending messages
// and adding reactions).

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'emoji.dart';
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

Future<void> showChannelPermissions(BuildContext context, GuildStore store, Json channel) =>
    Navigator.of(context).push(MaterialPageRoute(builder: (_) => ChannelPermissionsScreen(store: store, channel: channel)));

class ChannelPermissionsScreen extends StatefulWidget {
  const ChannelPermissionsScreen({super.key, required this.store, required this.channel});
  final GuildStore store;
  final Json channel;
  @override
  State<ChannelPermissionsScreen> createState() => _ChannelPermissionsScreenState();
}

class _ChannelPermissionsScreenState extends State<ChannelPermissionsScreen> {
  GuildStore get store => widget.store;
  List<Json>? overrides;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    try {
      final o =
          ((await store.guild.call('channel_overrides', {'server': store.serverId, 'channel': widget.channel['id']})) as List).cast<Json>();
      if (mounted) setState(() => overrides = o);
    } catch (e) {
      store.showNotice('$e');
      if (mounted) setState(() => overrides ??= []);
    }
  }

  Future<void> _set(Json target, Set<String> allow, Set<String> deny) async {
    await store.run(() async {
      await store.guild.call('set_channel_override', {
        'server': store.serverId,
        'channel': widget.channel['id'],
        'target_kind': target['kind'],
        'target_id': target['id'] ?? '',
        'allow': allow.toList(),
        'deny': deny.toList(),
      });
      await store.reload();
    });
    await _load();
  }

  Future<void> _add() async {
    final have = {for (final o in overrides ?? <Json>[]) '${o['kind']}:${o['id']}'};
    final roles = ((store.members?['roles'] as List?) ?? []).cast<Json>().where((r) => !have.contains('role:${r['id']}')).toList();
    final members = store.memberList.where((m) => !have.contains('member:${m['aci']}')).toList();
    final pick = await showModalBottomSheet<Json>(
      context: context,
      isScrollControlled: true,
      builder: (ctx) => SafeArea(
        child: ConstrainedBox(
          constraints: BoxConstraints(maxHeight: MediaQuery.sizeOf(ctx).height * 0.75),
          child: ListView(shrinkWrap: true, children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 16, 16, 8),
              child: Text('Add an override for…', style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
            ),
            if (!have.contains('everyone:'))
              ListTile(
                leading: const Icon(Icons.groups_rounded),
                title: const Text('@everyone'),
                onTap: () => Navigator.pop(ctx, {'kind': 'everyone', 'id': '', 'name': '@everyone'}),
              ),
            if (roles.isNotEmpty)
              Padding(
                padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
                child: Text('ROLES', style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
              ),
            for (final r in roles)
              ListTile(
                leading: Icon(Icons.shield_rounded, color: roleColor(r['color']) ?? Palette.muted),
                title: EmojiText(r['name'] as String, store: store),
                onTap: () => Navigator.pop(ctx, {'kind': 'role', 'id': r['id'], 'name': r['name']}),
              ),
            if (members.isNotEmpty)
              Padding(
                padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
                child: Text('MEMBERS', style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
              ),
            for (final m in members)
              ListTile(
                leading: CircleAvatar(
                  radius: 16,
                  backgroundColor: avatarColor(m['aci'] as String),
                  child: EmojiText(initialOf(m['name'] as String?), store: store),
                ),
                title: EmojiText(m['name'] as String? ?? '', store: store),
                onTap: () => Navigator.pop(ctx, {'kind': 'member', 'id': m['aci'], 'name': m['name']}),
              ),
          ]),
        ),
      ),
    );
    if (pick == null || !mounted) return;
    // Nothing set yet: show it so its choices can be made.
    setState(() => overrides = [
          ...?overrides,
          {...pick, 'allow': <String>[], 'deny': <String>[]}
        ]);
  }

  @override
  Widget build(BuildContext context) {
    final list = overrides;
    return Scaffold(
      appBar: AppBar(
        title: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          const Text('Permissions'),
          EmojiText('#${widget.channel['name']}', store: store, style: TextStyle(fontSize: 13, color: Palette.muted)),
        ]),
      ),
      floatingActionButton: FloatingActionButton.extended(
        onPressed: list == null ? null : _add,
        icon: const Icon(Icons.add),
        label: const Text('Add role or member'),
      ),
      body: list == null
          ? const Center(child: CircularProgressIndicator())
          : ListView(padding: const EdgeInsets.fromLTRB(12, 12, 12, 96), children: [
              Padding(
                padding: const EdgeInsets.fromLTRB(4, 0, 4, 12),
                child: Text(
                  'Overrides change what the server’s roles allow, in this channel only. A member’s own override wins over '
                  'their roles’, and a role’s over @everyone’s. People who manage the server aren’t limited.',
                  style: TextStyle(color: Palette.muted),
                ),
              ),
              if (list.isEmpty)
                Padding(
                  padding: const EdgeInsets.all(24),
                  child: Text('No overrides: everyone has what their roles give them.',
                      textAlign: TextAlign.center, style: TextStyle(color: Palette.muted)),
                ),
              for (final o in list) _OverrideCard(store: store, o: o, onChanged: (allow, deny) => _set(o, allow, deny)),
            ]),
    );
  }
}

class _OverrideCard extends StatelessWidget {
  const _OverrideCard({required this.store, required this.o, required this.onChanged});
  final GuildStore store;
  final Json o;
  final void Function(Set<String> allow, Set<String> deny) onChanged;

  @override
  Widget build(BuildContext context) {
    final allow = ((o['allow'] as List?) ?? []).cast<String>().toSet();
    final deny = ((o['deny'] as List?) ?? []).cast<String>().toSet();
    final kind = o['kind'] as String;
    final role =
        kind == 'role' ? ((store.members?['roles'] as List?) ?? []).cast<Json>().where((r) => r['id'] == o['id']).firstOrNull : null;
    return Card(
      color: Palette.sidebar,
      margin: const EdgeInsets.only(bottom: 12),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(14, 10, 6, 12),
        child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          Row(children: [
            Icon(
              switch (kind) { 'everyone' => Icons.groups_rounded, 'role' => Icons.shield_rounded, _ => Icons.person_rounded },
              color: role != null ? roleColor(role['color']) ?? Palette.muted : Palette.muted,
              size: 20,
            ),
            const SizedBox(width: 8),
            Expanded(
              child: EmojiText(kind == 'everyone' ? '@everyone' : o['name'] as String? ?? '',
                  store: store, style: TextStyle(fontWeight: FontWeight.w800, color: Palette.header)),
            ),
            IconButton(
              tooltip: 'Remove override',
              icon: const Icon(Icons.delete_outline_rounded, size: 20),
              onPressed: () => onChanged({}, {}),
            ),
          ]),
          // What an override can change, in core's words (the computer's too).
          for (final c in Pure.overrideChoices())
            for (final (perm, title, help) in [(c['key'] as String, c['label'] as String, c['help'] as String)])
            Padding(
              padding: const EdgeInsets.only(top: 8, right: 8),
              child: Row(children: [
                Expanded(
                  child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                    Text(title, style: TextStyle(fontWeight: FontWeight.w600, color: Palette.text)),
                    Text(help, style: TextStyle(fontSize: 12, color: Palette.muted)),
                  ]),
                ),
                SegmentedButton<String>(
                  showSelectedIcon: false,
                  style: const ButtonStyle(visualDensity: VisualDensity.compact),
                  segments: const [
                    ButtonSegment(value: 'deny', icon: Icon(Icons.close_rounded, size: 18), tooltip: 'Deny'),
                    ButtonSegment(value: 'inherit', icon: Icon(Icons.horizontal_rule_rounded, size: 18), tooltip: 'Inherit'),
                    ButtonSegment(value: 'allow', icon: Icon(Icons.check_rounded, size: 18), tooltip: 'Allow'),
                  ],
                  selected: {
                    allow.contains(perm)
                        ? 'allow'
                        : deny.contains(perm)
                            ? 'deny'
                            : 'inherit'
                  },
                  onSelectionChanged: (v) {
                    final a = {...allow}..remove(perm);
                    final d = {...deny}..remove(perm);
                    if (v.first == 'allow') a.add(perm);
                    if (v.first == 'deny') d.add(perm);
                    onChanged(a, d);
                  },
                ),
              ]),
            ),
        ]),
      ),
    );
  }
}
