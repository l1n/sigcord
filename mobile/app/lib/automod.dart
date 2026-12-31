// AutoMod (blocked words) and rules screening: the settings pages for
// people with Manage Server, the "Agree to the rules" sheet, and the cover
// over messages AutoMod flagged.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'emoji.dart';
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

List<Json> _roles(GuildStore store) =>
    ((store.members?['roles'] as List?) ?? []).cast<Json>().where((r) => r['name'] != '@everyone').toList();

/// Blocked words (one per line, `*` as a wildcard), roles it skips, and
/// what it does: mention spam, alerts, timeouts.
Future<void> showAutomod(BuildContext context, GuildStore store) async {
  Json st;
  try {
    st = await store.serverSettings();
  } catch (e) {
    store.showNotice('$e');
    return;
  }
  if (!context.mounted) return;
  final words = TextEditingController(text: ((st['automod_words'] as List?) ?? []).cast<String>().join('\n'));
  final exempt = ((st['automod_exempt'] as List?) ?? []).cast<String>().toSet();
  final roles = _roles(store);
  int? mentionLimit = st['automod_mention_limit'] as int?;
  final channels = store.allChannels.where((c) => c['id'] != null).toList();
  String? alertChannel = st['automod_alert_channel'] as String?;
  if (alertChannel != null && !channels.any((c) => c['id'] == alertChannel)) alertChannel = null;
  int? timeout = st['automod_timeout_secs'] as int?;
  // Core's lengths (Pure.automodTimeoutChoices), the desktop's too, Off
  // first; one set elsewhere stays a choice.
  final timeouts = Pure.automodTimeoutChoices(timeout);
  final seen = <String>{};
  final members = [
    for (final m in store.memberList)
      if (seen.add(m['aci'] as String)) m
  ];
  String? responder = st['automod_responder'] as String?;
  if (responder != null && !members.any((m) => m['aci'] == responder)) responder = null;
  // Preset word lists, the words they shouldn't catch, and the spam rule.
  List<Json> presets;
  try {
    presets = ((await store.guild.call('automod_presets')) as List).cast<Json>();
  } catch (_) {
    presets = [];
  }
  if (!context.mounted) return;
  final on = ((st['automod_presets'] as List?) ?? []).cast<String>().toSet();
  final allow = ((st['automod_allow'] as List?) ?? []).cast<String>().toList();
  var spam = st['automod_spam'] == true;
  final allowInput = TextEditingController();
  // Core's rule for typed words: commas or new lines, lowercased, no repeats.
  void addAllowed(void Function(void Function()) set) {
    final next = Pure.automodWords(allow, allowInput.text);
    set(() {
      allow
        ..clear()
        ..addAll(next);
      allowInput.clear();
    });
  }

  // The mention limit's row, as core words it for the limit now.
  Map<String, dynamic> mentionRow() => Pure.automodMentionLimit(mentionLimit);

  final ok = await Navigator.of(context).push<bool>(MaterialPageRoute(
    builder: (ctx) => StatefulBuilder(
      builder: (ctx, set) => Scaffold(
        appBar: AppBar(title: const Text('AutoMod'), actions: [
          TextButton(onPressed: () => Navigator.pop(ctx, true), child: const Text('Save')),
        ]),
        body: ListView(padding: const EdgeInsets.all(16), children: [
          Text(
            'Messages with these words aren’t sent from sigcord, and copies that reach the server from other '
            'Signal apps are covered for everyone using it. People who manage the server are never filtered.',
            style: TextStyle(color: Palette.muted),
          ),
          if (presets.isNotEmpty) ...[
            const SizedBox(height: 16),
            Text('COMMONLY FLAGGED WORDS', style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
            for (final p in presets)
              SwitchListTile(
                contentPadding: EdgeInsets.zero,
                title: Text(p['label'] as String? ?? p['id'] as String),
                subtitle: Text('${p['words']} words and phrases'),
                value: on.contains(p['id']),
                onChanged: (v) => set(() => v ? on.add(p['id'] as String) : on.remove(p['id'])),
              ),
            const SizedBox(height: 4),
            Text('Allowed words', style: TextStyle(fontWeight: FontWeight.w600, color: Palette.header)),
            Text('Words the lists above shouldn’t catch here.', style: TextStyle(fontSize: 12.5, color: Palette.muted)),
            const SizedBox(height: 6),
            Wrap(spacing: 6, runSpacing: 4, children: [
              for (final w in allow) InputChip(label: Text(w), deleteButtonTooltipMessage: Pure.spoken('remove', w), onDeleted: () => set(() => allow.remove(w))),
            ]),
            TextField(
              controller: allowInput,
              autocorrect: false,
              decoration: InputDecoration(
                hintText: 'Add a word',
                isDense: true,
                suffixIcon: IconButton(tooltip: 'Add', icon: const Icon(Icons.add_rounded), onPressed: () => addAllowed(set)),
              ),
              onSubmitted: (_) => addAllowed(set),
            ),
          ],
          const SizedBox(height: 20),
          Text('SPAM', style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
          SwitchListTile(
            contentPadding: EdgeInsets.zero,
            title: const Text('Block suspected spam'),
            subtitle: const Text('Flooding, the same message in several channels, and links from people who joined in the last 10 minutes'),
            value: spam,
            onChanged: (v) => set(() => spam = v),
          ),
          const SizedBox(height: 16),
          TextField(
            controller: words,
            minLines: 5,
            maxLines: 12,
            decoration: const InputDecoration(
              labelText: 'Blocked words',
              helperText: 'One per line. * matches anything: heck* blocks heck, hecking, …',
              alignLabelWithHint: true,
            ),
          ),
          const SizedBox(height: 20),
          Text('EXEMPT ROLES', style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
          const SizedBox(height: 6),
          if (roles.isEmpty) Text('No roles yet.', style: TextStyle(color: Palette.muted)),
          Wrap(spacing: 6, runSpacing: 4, children: [
            for (final r in roles)
              FilterChip(
                avatar: CircleAvatar(backgroundColor: roleColor(r['color']), radius: 6),
                label: EmojiText(r['name'] as String, store: store),
                selected: exempt.contains(r['id']),
                onSelected: (v) => set(() => v ? exempt.add(r['id'] as String) : exempt.remove(r['id'])),
              ),
          ]),
          const SizedBox(height: 24),
          Text('MENTION SPAM', style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
          // Core's row: its words and Discord's range.
          SwitchListTile(
            key: const ValueKey('automod-mentions'),
            contentPadding: EdgeInsets.zero,
            title: Text(mentionRow()['title'] as String),
            subtitle: Text(mentionRow()['summary'] as String),
            value: mentionLimit != null,
            onChanged: (v) => set(() => mentionLimit = v ? mentionRow()['value'] as int : null),
          ),
          if (mentionLimit != null)
            Slider(
              value: (mentionRow()['value'] as int).toDouble(),
              min: (mentionRow()['min'] as int).toDouble(),
              max: (mentionRow()['max'] as int).toDouble(),
              divisions: (mentionRow()['max'] as int) - (mentionRow()['min'] as int),
              label: '${mentionRow()['value']}',
              onChanged: (v) => set(() => mentionLimit = Pure.automodMentionClamp(v.round())),
            ),
          const SizedBox(height: 12),
          Text('WHEN A MESSAGE IS FLAGGED', style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
          const SizedBox(height: 4),
          Text(
            'For messages sent from Signal’s own apps, which can’t be stopped before they’re sent.',
            style: TextStyle(fontSize: 12.5, color: Palette.muted),
          ),
          const SizedBox(height: 10),
          DropdownButtonFormField<String?>(
            initialValue: alertChannel,
            isExpanded: true,
            decoration: const InputDecoration(labelText: 'Send an alert to'),
            items: [
              const DropdownMenuItem(value: null, child: Text('No alerts')),
              for (final c in channels)
                DropdownMenuItem(value: c['id'] as String, child: EmojiText('#${c['name']}', store: store, maxLines: 1)),
            ],
            onChanged: (v) => set(() => alertChannel = v),
          ),
          const SizedBox(height: 10),
          DropdownButtonFormField<int?>(
            initialValue: timeout,
            isExpanded: true,
            decoration: const InputDecoration(labelText: 'Time out the sender'),
            items: [for (final c in timeouts) DropdownMenuItem(value: c['secs'] as int?, child: Text(c['label'] as String))],
            onChanged: (v) => set(() => timeout = v),
          ),
          const SizedBox(height: 10),
          DropdownButtonFormField<String?>(
            initialValue: responder,
            isExpanded: true,
            decoration: const InputDecoration(
              labelText: 'Whose app acts',
              helperText: 'Posts the alerts and times people out. It needs sigcord running.',
            ),
            items: [
              const DropdownMenuItem(value: null, child: Text('The owner’s (default)')),
              for (final m in members)
                DropdownMenuItem(value: m['aci'] as String, child: EmojiText(m['name'] as String? ?? '', store: store, maxLines: 1)),
            ],
            onChanged: (v) => set(() => responder = v),
          ),
        ]),
      ),
    ),
  ));
  if (ok != true) return;
  if (allowInput.text.trim().isNotEmpty) addAllowed((f) => f());
  final list = Pure.automodWords(const [], words.text);
  await store.run(() async {
    await store.guild.call('set_automod', {'server': store.serverId, 'words': list, 'exempt_roles': exempt.toList()});
    await store.guild.call('set_automod_filters', {'server': store.serverId, 'presets': on.toList(), 'allow': allow, 'spam': spam});
    await store.guild.call('set_automod_actions', {
      'server': store.serverId,
      'mention_limit': mentionLimit,
      'alert_channel': alertChannel,
      'timeout_secs': timeout,
      'responder': responder,
    });
    // Core's sentence, the computer's too.
    store.showNotice(Pure.automodSaved(lists: on.length, words: list.length, spam: spam, mentionLimit: mentionLimit));
    await store.reload();
  });
}

/// The rules new members agree to before posting. None turns screening off.
Future<void> showRulesEditor(BuildContext context, GuildStore store) async {
  Json st;
  try {
    st = await store.serverSettings();
  } catch (e) {
    store.showNotice('$e');
    return;
  }
  if (!context.mounted) return;
  final rules = [for (final r in ((st['rules'] as List?) ?? []).cast<String>()) TextEditingController(text: r)];
  if (rules.isEmpty) rules.add(TextEditingController());
  final ok = await Navigator.of(context).push<bool>(MaterialPageRoute(
    builder: (ctx) => StatefulBuilder(
      builder: (ctx, set) => Scaffold(
        appBar: AppBar(title: const Text('Rules'), actions: [
          TextButton(onPressed: () => Navigator.pop(ctx, true), child: const Text('Save')),
        ]),
        body: ListView(padding: const EdgeInsets.all(16), children: [
          Text(
            'Members agree to these before they can post or react. Changing them asks everyone to agree again. '
            'Leave none to turn screening off.',
            style: TextStyle(color: Palette.muted),
          ),
          const SizedBox(height: 12),
          for (var i = 0; i < rules.length; i++)
            Padding(
              padding: const EdgeInsets.only(bottom: 8),
              child: TextField(
                controller: rules[i],
                minLines: 1,
                maxLines: 4,
                // Core's longest rule (Discord's 300), the computer's box's too.
                maxLength: Pure.limits['rule_chars'] as int,
                decoration: InputDecoration(
                  labelText: 'Rule ${i + 1}',
                  suffixIcon: IconButton(
                    tooltip: 'Remove rule',
                    icon: const Icon(Icons.close),
                    onPressed: () => set(() => rules.removeAt(i).dispose()),
                  ),
                ),
              ),
            ),
          Align(
            alignment: Alignment.centerLeft,
            child: TextButton.icon(
              onPressed: rules.length >= (Pure.limits['rules'] as int) ? null : () => set(() => rules.add(TextEditingController())),
              icon: const Icon(Icons.add),
              label: const Text('Add rule'),
            ),
          ),
        ]),
      ),
    ),
  ));
  if (ok != true) return;
  await store.run(() async {
    await store.guild.call('set_rules', {
      'server': store.serverId,
      'rules': [
        for (final r in rules)
          if (r.text.trim().isNotEmpty) r.text.trim()
      ]
    });
    await store.reload();
  });
}

/// The server's rules, and (when we haven't yet) an Agree button.
Future<void> showRulesSheet(BuildContext context, GuildStore store) async {
  final rules = ((store.tree?['rules'] as List?) ?? []).cast<String>();
  final must = store.tree?['must_agree'] == true || screenshotFlags.contains('must-agree');
  // Core's words, the computer's too.
  final w = Pure.rulesWords(store.tree?['name'] as String? ?? '');
  final agreed = await showModalBottomSheet<bool>(
    context: context,
    isScrollControlled: true,
    builder: (ctx) => SafeArea(
      child: ConstrainedBox(
        constraints: BoxConstraints(maxHeight: MediaQuery.sizeOf(ctx).height * 0.8),
        child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 16, 16, 4),
            child: EmojiText(w['sheet_title'] as String,
                store: store, style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
          ),
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 0, 16, 8),
            child: Text((must ? w['must'] : w['agreed']) as String, style: TextStyle(color: Palette.muted)),
          ),
          if (rules.isEmpty)
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 0, 16, 8),
              child: Text(w['empty'] as String, style: TextStyle(color: Palette.muted)),
            ),
          Flexible(
            child: ListView(shrinkWrap: true, padding: const EdgeInsets.symmetric(horizontal: 16), children: [
              for (var i = 0; i < rules.length; i++)
                Container(
                  margin: const EdgeInsets.only(bottom: 8),
                  padding: const EdgeInsets.all(12),
                  decoration: BoxDecoration(color: Palette.rail, borderRadius: BorderRadius.circular(8)),
                  child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
                    Text('${i + 1}.', style: TextStyle(fontWeight: FontWeight.w800, color: Palette.header)),
                    const SizedBox(width: 10),
                    Expanded(child: EmojiText(rules[i], store: store, style: TextStyle(color: Palette.text))),
                  ]),
                ),
            ]),
          ),
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 8, 16, 12),
            child: must
                ? Row(mainAxisAlignment: MainAxisAlignment.end, children: [
                    TextButton(onPressed: () => Navigator.pop(ctx, false), child: Text(w['not_now'] as String)),
                    const SizedBox(width: 8),
                    FilledButton.icon(
                      onPressed: () => Navigator.pop(ctx, true),
                      icon: const Icon(Icons.check_rounded),
                      label: Text(w['agree'] as String),
                    ),
                  ])
                : OutlinedButton(onPressed: () => Navigator.pop(ctx, false), child: Text(w['close'] as String)),
          ),
        ]),
      ),
    ),
  );
  if (agreed != true) return;
  screenshotFlags.remove('must-agree');
  await store.run(() async {
    await store.guild.call('agree_to_rules', {'server': store.serverId});
    await store.reload();
  });
}

/// In place of the composer until we agree to the server's rules.
class AgreeBar extends StatelessWidget {
  const AgreeBar({super.key, required this.store});
  final GuildStore store;
  @override
  Widget build(BuildContext context) {
    // Core's words, the computer's too.
    final w = Pure.rulesWords(store.tree?['name'] as String? ?? '');
    return SafeArea(
      top: false,
      child: Container(
        color: Palette.on(context).sidebar,
        padding: const EdgeInsets.fromLTRB(16, 10, 12, 10),
        child: Row(children: [
          Icon(Icons.rule_rounded, color: Palette.muted),
          const SizedBox(width: 10),
          Expanded(
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
              Text(w['bar_title'] as String, style: TextStyle(fontWeight: FontWeight.w700, color: Palette.header)),
              EmojiText(w['bar_text'] as String, store: store, style: TextStyle(color: Palette.text)),
            ]),
          ),
          const SizedBox(width: 8),
          FilledButton(onPressed: () => showRulesSheet(context, store), child: Text(w['read_rules'] as String)),
        ]),
      ),
    );
  }
}

/// A message AutoMod flagged: covered until tapped.
class FlaggedCover extends StatefulWidget {
  const FlaggedCover({super.key, required this.child});
  final Widget child;
  @override
  State<FlaggedCover> createState() => _FlaggedCoverState();
}

class _FlaggedCoverState extends State<FlaggedCover> {
  bool shown = false;
  @override
  Widget build(BuildContext context) {
    if (shown) return widget.child;
    return Semantics(button: true, child: InkWell(
      borderRadius: BorderRadius.circular(6),
      onTap: () => setState(() => shown = true),
      child: Container(
        margin: const EdgeInsets.only(top: 2),
        padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
        decoration: BoxDecoration(color: Palette.rail, borderRadius: BorderRadius.circular(6), border: Border.all(color: Palette.divider)),
        child: Row(mainAxisSize: MainAxisSize.min, children: [
          Icon(Icons.shield_outlined, size: 17, color: Palette.warning),
          const SizedBox(width: 8),
          Flexible(child: Text('Flagged by AutoMod, tap to show', style: TextStyle(color: Palette.muted, fontStyle: FontStyle.italic))),
        ]),
      ),
    ));
  }
}
