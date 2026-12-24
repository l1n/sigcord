// Slash commands: a bot's app answers "/weather Paris" sent as an ordinary
// message, quoting it. The composer offers them as you type "/", and server
// settings lists them by bot.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'dms.dart' show PersonAvatar;
import 'emoji.dart';
import 'mod_reason.dart' show confirmAsk;
import 'pure.dart';
import 'slash_builtin.dart' show BuiltinAvatar, BuiltinBadge;
import 'store.dart';
import 'theme.dart';

/// The composer's list while the draft is "/" and a name: tapping one fills
/// in "/name ".
class CommandSuggestions extends StatelessWidget {
  const CommandSuggestions({super.key, required this.store, required this.typed, required this.commands, required this.onPick});
  final GuildStore store;
  final String typed;
  final List<Json> commands;
  final void Function(Json) onPick;

  @override
  Widget build(BuildContext context) => Container(
        constraints: const BoxConstraints(maxHeight: 260),
        decoration: BoxDecoration(color: Palette.sidebar, border: Border(top: BorderSide(color: Palette.rail))),
        // The tiles' ink paints on this, above the box's colour.
        child: Material(
          type: MaterialType.transparency,
          child: ListView(shrinkWrap: true, padding: const EdgeInsets.symmetric(vertical: 4), children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 6, 16, 2),
              child: Text(typed.length > 1 ? 'COMMANDS MATCHING ${typed.toUpperCase()}' : 'COMMANDS',
                  style: TextStyle(fontSize: 11.5, fontWeight: FontWeight.w700, color: Palette.muted)),
            ),
            for (final c in commands)
              ListTile(
                dense: true,
                visualDensity: VisualDensity.compact,
                leading: c['builtin'] == true
                    ? const BuiltinAvatar()
                    : PersonAvatar(store: store, name: c['bot_name'] as String? ?? '', seed: c['bot'] as String? ?? '', radius: 14),
                title: Text.rich(TextSpan(children: [
                  TextSpan(text: '/${c['name']}', style: TextStyle(fontWeight: FontWeight.w700, color: Palette.header)),
                  if ((c['usage'] as String? ?? '').isNotEmpty)
                    TextSpan(text: '  ${c['usage']}', style: TextStyle(fontFamily: 'monospace', fontSize: 12.5, color: Palette.muted)),
                ])),
                subtitle: (c['description'] as String? ?? '').isEmpty
                    ? null
                    : Text(c['description'] as String,
                        maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(color: Palette.text)),
                trailing: c['builtin'] == true
                    ? const BuiltinBadge()
                    : (c['app'] as String? ?? '').isNotEmpty
                        ? const AppBadge()
                    : ConstrainedBox(
                        constraints: const BoxConstraints(maxWidth: 96),
                        child: EmojiText(c['bot_name'] as String? ?? '',
                            store: store, maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 12, color: Palette.muted)),
                      ),
                onTap: () => onPick(c),
              ),
          ]),
        ),
      );
}

Future<void> showSlashCommands(BuildContext context, GuildStore store) async {
  final server = store.serverId;
  if (server == null) return;
  await Navigator.of(context).push(MaterialPageRoute<void>(builder: (_) => SlashCommandsScreen(store: store, server: server)));
}

/// A server's commands, grouped by the bot whose app answers them.
class SlashCommandsScreen extends StatefulWidget {
  const SlashCommandsScreen({super.key, required this.store, required this.server});
  final GuildStore store;
  final String server;
  @override
  State<SlashCommandsScreen> createState() => _SlashCommandsScreenState();
}

class _SlashCommandsScreenState extends State<SlashCommandsScreen> {
  List<Json>? commands;
  GuildStore get store => widget.store;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    try {
      final list = ((await store.guild.call('commands', {'server': widget.server, 'prefix': ''})) as List).cast<Json>();
      if (mounted) setState(() => commands = list);
    } catch (e) {
      store.showNotice('$e');
      if (mounted) setState(() => commands = []);
    }
  }

  /// Who may use [c], and where: Discord's per-command permissions.
  Future<void> _editAccess(Json c) async {
    final roles = <String>{...((c['roles'] as List?) ?? const []).cast<String>()};
    final channels = <String>{...((c['channels'] as List?) ?? const []).cast<String>()};
    final allRoles = ((store.members?['roles'] as List?) ?? const []).cast<Json>();
    final allChannels = store.allChannels.where((ch) => ch['kind'] != 'group' && ch['kind'] != 'dm').toList();
    final save = await showModalBottomSheet<bool>(
      context: context,
      isScrollControlled: true,
      showDragHandle: true,
      builder: (context) => StatefulBuilder(
        builder: (context, set) => SafeArea(
          child: Padding(
            padding: const EdgeInsets.fromLTRB(16, 0, 16, 16),
            child: SingleChildScrollView(
              child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
                Text('/${c['name']}', style: const TextStyle(fontSize: 18, fontWeight: FontWeight.w700)),
                const SizedBox(height: 12),
                Text('ROLES', style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
                Text(roles.isEmpty ? 'Everyone can use it. Pick roles to allow only them.' : 'Only these roles can use it, and whoever can manage commands.',
                    style: TextStyle(color: Palette.muted)),
                const SizedBox(height: 6),
                Wrap(spacing: 6, runSpacing: 6, children: [
                  for (final r in allRoles)
                    FilterChip(
                      label: Text(r['name'] as String),
                      selected: roles.contains(r['id']),
                      onSelected: (on) => set(() => on ? roles.add(r['id'] as String) : roles.remove(r['id'])),
                    ),
                  if (allRoles.isEmpty) Text('No roles yet.', style: TextStyle(color: Palette.muted)),
                ]),
                const SizedBox(height: 16),
                Text('CHANNELS', style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
                Text(channels.isEmpty ? 'Usable in every channel. Pick channels to allow only them.' : 'Only in these channels.',
                    style: TextStyle(color: Palette.muted)),
                const SizedBox(height: 6),
                Wrap(spacing: 6, runSpacing: 6, children: [
                  for (final ch in allChannels)
                    FilterChip(
                      label: Text('#${ch['name']}'),
                      selected: channels.contains(ch['id']),
                      onSelected: (on) => set(() => on ? channels.add(ch['id'] as String) : channels.remove(ch['id'])),
                    ),
                ]),
                const SizedBox(height: 16),
                Row(mainAxisAlignment: MainAxisAlignment.end, children: [
                  TextButton(onPressed: () => Navigator.pop(context, false), child: const Text('Cancel')),
                  const SizedBox(width: 8),
                  FilledButton(onPressed: () => Navigator.pop(context, true), child: const Text('Save')),
                ]),
              ]),
            ),
          ),
        ),
      ),
    );
    if (save != true) return;
    await store.run(() async {
      await store.guild.call('set_command_access', {'server': widget.server, 'name': c['name'], 'roles': roles.toList(), 'channels': channels.toList()});
    });
    await _load();
  }

  Future<void> _remove(String bot, String name, int n) async {
    // Core's question, the desktop's too.
    if (!await confirmAsk(context, store, Pure.removeCommandsConfirm(name, n))) return;
    await store.run(() async {
      await store.guild.call('register_commands', {'server': widget.server, 'bot': bot, 'commands': []});
      store.showNotice('Removed $name’s commands.');
    });
    await _load();
  }

  @override
  Widget build(BuildContext context) {
    final list = commands;
    final bots = <String, List<Json>>{};
    for (final c in list ?? const <Json>[]) {
      bots.putIfAbsent(c['bot'] as String, () => []).add(c);
    }
    final canRemove = store.can('manage_webhooks');
    return Scaffold(
      appBar: AppBar(title: const Text('Slash commands')),
      body: list == null
          ? const Center(child: CircularProgressIndicator())
          : ListView(padding: const EdgeInsets.symmetric(vertical: 8), children: [
              Padding(
                padding: const EdgeInsets.fromLTRB(16, 4, 16, 12),
                child: Text(
                  'Type / in a channel to use one. It’s sent as an ordinary message, and the bot’s app answers with a reply. '
                  'Each person can use 5 a minute.',
                  style: TextStyle(color: Palette.muted),
                ),
              ),
              if (bots.isEmpty)
                Padding(
                  padding: const EdgeInsets.all(24),
                  child: Text(
                    'No commands yet. A bot account with Manage webhooks adds its own; it needs its app running to answer them.',
                    textAlign: TextAlign.center,
                    style: TextStyle(color: Palette.muted),
                  ),
                ),
              for (final MapEntry(key: bot, value: cmds) in bots.entries) ...[
                Padding(
                  padding: const EdgeInsets.fromLTRB(16, 12, 8, 4),
                  child: Row(children: [
                    PersonAvatar(store: store, name: cmds.first['bot_name'] as String? ?? '', seed: bot, radius: 14),
                    const SizedBox(width: 10),
                    Expanded(
                      child: EmojiText('${cmds.first['bot_name']}'.toUpperCase(),
                          store: store, style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
                    ),
                    if (canRemove)
                      TextButton(
                        onPressed: () => _remove(bot, cmds.first['bot_name'] as String? ?? 'this bot', cmds.length),
                        style: TextButton.styleFrom(foregroundColor: Palette.danger),
                        child: const Text('Remove'),
                      ),
                  ]),
                ),
                for (final c in cmds)
                  ListTile(
                    leading: Icon(Icons.terminal_rounded, color: Palette.muted),
                    title: Text.rich(TextSpan(children: [
                      TextSpan(text: '/${c['name']}', style: const TextStyle(fontWeight: FontWeight.w700)),
                      if ((c['usage'] as String? ?? '').isNotEmpty)
                        TextSpan(
                            text: '  ${c['usage']}', style: TextStyle(fontFamily: 'monospace', fontSize: 13, color: Palette.muted)),
                    ])),
                    subtitle: Text.rich(TextSpan(children: [
                      if ((c['description'] as String? ?? '').isNotEmpty) TextSpan(text: '${c['description']}\n'),
                      WidgetSpan(child: Icon(Icons.lock_outline, size: 13, color: Palette.muted)),
                      TextSpan(text: ' ${c['access'] ?? 'Everyone'}', style: TextStyle(fontSize: 12, color: Palette.muted)),
                    ])),
                    onTap: canRemove ? () => _editAccess(c) : null,
                  ),
              ],
            ]),
    );
  }
}

/// What a command being typed takes (Discord's options): tap an option to
/// add "name: ", or a choice for the one being typed.
/// "APP": a bot's app, as Discord marks them.
class AppBadge extends StatelessWidget {
  const AppBadge({super.key});
  @override
  Widget build(BuildContext context) => Container(
        padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 1),
        decoration: BoxDecoration(color: Palette.accent, borderRadius: BorderRadius.circular(3)),
        child: Text('APP', style: TextStyle(fontSize: 10.5, fontWeight: FontWeight.w800, color: Palette.onAccent)),
      );
}

/// Where an installed app's command goes, under it.
String appNote(String app) => 'Goes to $app privately. Its answer is posted here under your name.';

class CommandOptionsHint extends StatelessWidget {
  const CommandOptionsHint({super.key, required this.hint, required this.onAdd, required this.onChoice});
  final Json hint;
  final void Function(String name) onAdd;
  final void Function(String choice) onChoice;

  @override
  Widget build(BuildContext context) {
    final options = ((hint['options'] as List?) ?? const []).cast<Json>();
    final current = hint['current'] as String? ?? '';
    final cur = options.where((o) => o['name'] == current).firstOrNull;
    final choices = ((hint['choices'] as List?) ?? const []).cast<String>();
    final problem = hint['problem'] as String? ?? '';
    final app = hint['app'] as String? ?? '';
    return Container(
      width: double.infinity,
      padding: const EdgeInsets.fromLTRB(16, 8, 16, 8),
      decoration: BoxDecoration(color: Palette.sidebar, border: Border(top: BorderSide(color: Palette.rail))),
      child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
        Wrap(spacing: 6, runSpacing: 6, crossAxisAlignment: WrapCrossAlignment.center, children: [
          Text('/${hint['name']}', style: TextStyle(fontWeight: FontWeight.w700, color: Palette.header)),
          for (final o in options)
            ChoiceChip(
              visualDensity: VisualDensity.compact,
              label: Text('${o['name']}${o['required'] == true ? ' *' : ''}'),
              avatar: o['filled'] == true ? const Icon(Icons.check, size: 14) : null,
              selected: o['name'] == current,
              onSelected: o['name'] == current ? (_) {} : (o['filled'] == true ? null : (_) => onAdd(o['name'] as String)),
            ),
        ]),
        if (cur != null)
          Padding(
            padding: const EdgeInsets.only(top: 6),
            child: Text.rich(TextSpan(children: [
              TextSpan(text: '${cur['name']} ', style: TextStyle(fontWeight: FontWeight.w700, color: Palette.header)),
              TextSpan(text: cur['kind'] as String? ?? '', style: TextStyle(color: Palette.muted)),
              if ((cur['description'] as String? ?? '').isNotEmpty) TextSpan(text: ' — ${cur['description']}', style: TextStyle(color: Palette.muted)),
            ])),
          ),
        if (choices.isNotEmpty)
          Padding(
            padding: const EdgeInsets.only(top: 6),
            child: Wrap(spacing: 6, runSpacing: 6, children: [for (final c in choices) ActionChip(label: Text(c), onPressed: () => onChoice(c))]),
          ),
        if (problem.isNotEmpty)
          Padding(padding: const EdgeInsets.only(top: 4), child: Text(problem, style: TextStyle(fontSize: 12, color: Palette.muted))),
        if (app.isNotEmpty)
          Padding(
            padding: const EdgeInsets.only(top: 6),
            child: Row(children: [
              const AppBadge(),
              const SizedBox(width: 6),
              Expanded(child: Text(appNote(app), style: TextStyle(fontSize: 12, color: Palette.muted))),
            ]),
          ),
      ]),
    );
  }
}

/// "Apps" in a message's or member's sheet: the server's message (or user)
/// commands. Using one sends "/name" replying to the message, or
/// "/name @them": ordinary messages, so Signal's own apps can use them too.
class AppsTiles extends StatelessWidget {
  const AppsTiles({super.key, required this.store, required this.kind, required this.onUse});
  final GuildStore store;
  final String kind;
  final void Function(String name) onUse;

  @override
  Widget build(BuildContext context) => FutureBuilder<List<Json>>(
        future: store.menuCommands(kind),
        builder: (context, snap) {
          final list = snap.data ?? const [];
          if (list.isEmpty) return const SizedBox.shrink();
          return Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 10, 16, 2),
              child: Text('APPS', style: TextStyle(fontSize: 11.5, fontWeight: FontWeight.w700, color: Palette.muted)),
            ),
            for (final c in list)
              ListTile(
                leading: PersonAvatar(store: store, name: c['bot_name'] as String? ?? '', seed: c['bot'] as String? ?? '', radius: 14),
                title: Text((c['description'] as String? ?? '').isEmpty ? '/${c['name']}' : c['description'] as String),
                subtitle: Text('/${c['name']} · ${c['bot_name']}'),
                onTap: () => onUse(c['name'] as String),
              ),
          ]);
        },
      );
}

/// A bot's select menu: its choices in a sheet. One choice is sent on a
/// tap; with more allowed, tick them and send. Returns the values picked,
/// or null.
Future<List<String>?> showSelectMenu(BuildContext context, GuildStore store, Json menu) {
  final options = ((menu['options'] as List?) ?? const []).cast<Json>();
  // How many it takes, and its rule's words, from the message's view
  // (DESIGN.md, The message view).
  final min = (menu['min'] as int?) ?? 0;
  final max = (menu['max_picks'] as int?) ?? 1;
  final rule = menu['rule'] as String? ?? '';
  final picked = <String>[];
  return showModalBottomSheet<List<String>>(
    context: context,
    isScrollControlled: true,
    builder: (ctx) => StatefulBuilder(
      builder: (ctx, set) => SafeArea(
        child: ConstrainedBox(
          constraints: BoxConstraints(maxHeight: MediaQuery.of(ctx).size.height * 0.75),
          child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(20, 16, 20, 4),
              child: EmojiText(menu['label'] as String? ?? '', store: store, style: TextStyle(fontSize: 17, fontWeight: FontWeight.w700, color: Palette.header)),
            ),
            if (max > 1)
              Padding(
                padding: const EdgeInsets.fromLTRB(20, 0, 20, 4),
                child: Text(rule, style: TextStyle(color: Palette.muted)),
              ),
            Flexible(
              child: ListView(shrinkWrap: true, children: [
                for (final o in options)
                  if (max <= 1)
                    ListTile(
                      title: EmojiText(o['label'] as String? ?? '', store: store),
                      subtitle: (o['description'] as String? ?? '').isEmpty ? null : Text(o['description'] as String),
                      onTap: () => Navigator.pop(ctx, [o['value'] as String]),
                    )
                  else
                    CheckboxListTile(
                      value: picked.contains(o['value']),
                      title: EmojiText(o['label'] as String? ?? '', store: store),
                      subtitle: (o['description'] as String? ?? '').isEmpty ? null : Text(o['description'] as String),
                      onChanged: !picked.contains(o['value']) && picked.length >= max
                          ? null
                          : (v) => set(() => v == true ? picked.add(o['value'] as String) : picked.remove(o['value'])),
                    ),
              ]),
            ),
            if (max > 1)
              Padding(
                padding: const EdgeInsets.fromLTRB(20, 8, 20, 12),
                child: FilledButton(
                  onPressed: picked.length >= min && picked.length <= max ? () => Navigator.pop(ctx, List<String>.of(picked)) : null,
                  child: const Text('Send'),
                ),
              ),
          ]),
        ),
      ),
    ),
  );
}

