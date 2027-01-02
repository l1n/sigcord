// AutoMod (blocked words) and rules screening: the settings pages for
// people with Manage Server, the "Agree to the rules" sheet, and the cover
// over messages AutoMod flagged.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'emoji.dart';
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

/// A word of these screens, asked of core (guild_core::server_words::automod).
String _w(String key) => Pure.serverWords('automod')[key] as String;

List<Json> _roles(GuildStore store) =>
    ((store.members?['roles'] as List?) ?? []).cast<Json>().where((r) => r['name'] != '@everyone').toList();

/// A page of settings with a Save, which closes it once they're saved.
/// Refused or cut off, it stays with what was typed, and the notice says why.
class _Saved extends StatefulWidget {
  const _Saved({required this.title, required this.save, required this.body});
  final String title;

  /// Whether they're saved now.
  final Future<bool> Function() save;
  final Widget Function(StateSetter set) body;

  @override
  State<_Saved> createState() => _SavedState();
}

class _SavedState extends State<_Saved> {
  bool busy = false;

  Future<void> _save() async {
    final route = ModalRoute.of(context);
    setState(() => busy = true);
    final ok = await widget.save();
    if (!mounted) return;
    setState(() => busy = false);
    if (!ok || route == null || !route.isActive) return;
    // Under what came up meanwhile, it goes from there.
    route.isCurrent ? Navigator.pop(context) : Navigator.removeRoute(context, route);
  }

  @override
  Widget build(BuildContext context) => Scaffold(
        appBar: AppBar(title: Text(widget.title), actions: [
          TextButton(onPressed: busy ? null : _save, child: Text(Pure.button('save'))),
        ]),
        body: AbsorbPointer(absorbing: busy, child: widget.body(setState)),
      );
}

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
  final owner = members.where((m) => m['is_owner'] == true).map((m) => m['name'] as String? ?? '').firstOrNull ?? '';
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

  final server = store.serverId;
  Future<bool> save() async {
    if (allowInput.text.trim().isNotEmpty) addAllowed((f) => f());
    final list = Pure.automodWords(const [], words.text);
    var ok = false;
    await store.run(() async {
      await store.guild.call('set_automod', {'server': server, 'words': list, 'exempt_roles': exempt.toList()});
      await store.guild.call('set_automod_filters', {'server': server, 'presets': on.toList(), 'allow': allow, 'spam': spam});
      await store.guild.call('set_automod_actions', {
        'server': server,
        'mention_limit': mentionLimit,
        'alert_channel': alertChannel,
        'timeout_secs': timeout,
        'responder': responder,
      });
      ok = true;
      // Core's sentence, the computer's too.
      store.showNotice(Pure.automodSaved(lists: on.length, words: list.length, spam: spam, mentionLimit: mentionLimit));
      await store.reload();
    });
    return ok;
  }

  await Navigator.of(context).push(MaterialPageRoute<void>(
    builder: (_) => _Saved(
      title: Pure.page('automod'),
      save: save,
      body: (set) => ListView(padding: const EdgeInsets.all(16), children: [
        Text(_w('intro'), style: TextStyle(color: Palette.muted)),
        if (presets.isNotEmpty) ...[
          const SizedBox(height: 16),
          Text(_w('lists_heading'), style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
          for (final p in presets)
            SwitchListTile(
              contentPadding: EdgeInsets.zero,
              title: Text(p['label'] as String? ?? p['id'] as String),
              subtitle: Text(Pure.serverLine('list_size', {'words': p['words'] as int? ?? 0})),
              value: on.contains(p['id']),
              onChanged: (v) => set(() => v ? on.add(p['id'] as String) : on.remove(p['id'])),
            ),
          const SizedBox(height: 4),
          Text(_w('allowed'), style: TextStyle(fontWeight: FontWeight.w600, color: Palette.header)),
          Text(_w('allowed_note'), style: TextStyle(fontSize: 12.5, color: Palette.muted)),
          const SizedBox(height: 6),
          Wrap(spacing: 6, runSpacing: 4, children: [
            for (final w in allow) InputChip(label: Text(w), deleteButtonTooltipMessage: Pure.spokenDoes('remove', w), onDeleted: () => set(() => allow.remove(w))),
          ]),
          TextField(
            controller: allowInput,
            autocorrect: false,
            decoration: InputDecoration(
              hintText: _w('allowed_hint'),
              hintMaxLines: 2,
              isDense: true,
              suffixIcon: IconButton(tooltip: _w('add'), icon: const Icon(Icons.add_rounded), onPressed: () => addAllowed(set)),
            ),
            onSubmitted: (_) => addAllowed(set),
          ),
        ],
        const SizedBox(height: 20),
        Text(_w('spam_heading'), style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
        SwitchListTile(
          contentPadding: EdgeInsets.zero,
          title: Text(_w('spam')),
          subtitle: Text(_w('spam_note')),
          value: spam,
          onChanged: (v) => set(() => spam = v),
        ),
        const SizedBox(height: 16),
        TextField(
          controller: words,
          minLines: 5,
          maxLines: 12,
          decoration: InputDecoration(
            labelText: _w('blocked'),
            helperText: Pure.sentences([_w('one_per_line'), _w('wildcards')]),
            helperMaxLines: 5,
            alignLabelWithHint: true,
          ),
        ),
        const SizedBox(height: 20),
        Text(_w('exempt_heading'), style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
        Text(_w('exempt_note'), style: TextStyle(fontSize: 12.5, color: Palette.muted)),
        const SizedBox(height: 6),
        if (roles.isEmpty) Text(Pure.serverWords('roles')['none'] as String, style: TextStyle(color: Palette.muted)),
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
        Text(_w('mentions_heading'), style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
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
        Text(_w('flagged_heading'), style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
        const SizedBox(height: 4),
        Text(_w('flagged_note'), style: TextStyle(fontSize: 12.5, color: Palette.muted)),
        const SizedBox(height: 10),
        DropdownButtonFormField<String?>(
          initialValue: alertChannel,
          isExpanded: true,
          decoration: InputDecoration(labelText: _w('alerts')),
          items: [
            DropdownMenuItem(value: null, child: Text(_w('no_alerts'))),
            for (final c in channels)
              DropdownMenuItem(value: c['id'] as String, child: EmojiText('#${c['name']}', store: store, maxLines: 1)),
          ],
          onChanged: (v) => set(() => alertChannel = v),
        ),
        const SizedBox(height: 10),
        DropdownButtonFormField<int?>(
          initialValue: timeout,
          isExpanded: true,
          decoration: InputDecoration(labelText: _w('time_out')),
          items: [for (final c in timeouts) DropdownMenuItem(value: c['secs'] as int?, child: Text(c['label'] as String))],
          onChanged: (v) => set(() => timeout = v),
        ),
        const SizedBox(height: 10),
        DropdownButtonFormField<String?>(
          initialValue: responder,
          isExpanded: true,
          decoration: InputDecoration(labelText: _w('responder'), helperText: _w('responder_note'), helperMaxLines: 8),
          items: [
            DropdownMenuItem(value: null, child: EmojiText(Pure.serverLine('owner_acts', {'name': owner}), store: store, ours: true, maxLines: 1)),
            for (final m in members)
              DropdownMenuItem(value: m['aci'] as String, child: EmojiText(m['name'] as String? ?? '', store: store, maxLines: 1)),
          ],
          onChanged: (v) => set(() => responder = v),
        ),
      ]),
    ),
  ));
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
  final server = store.serverId;
  Future<bool> save() async {
    var ok = false;
    await store.run(() async {
      await store.guild.call('set_rules', {
        'server': server,
        'rules': [
          for (final r in rules)
            if (r.text.trim().isNotEmpty) r.text.trim()
        ]
      });
      ok = true;
      await store.reload();
    });
    return ok;
  }

  await Navigator.of(context).push(MaterialPageRoute<void>(
    builder: (_) => _Saved(
      title: Pure.page('rules'),
      save: save,
      body: (set) => ListView(padding: const EdgeInsets.all(16), children: [
        Text(Pure.serverLine('rules_intro'), style: TextStyle(color: Palette.muted)),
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
                labelText: Pure.serverLine('nth_rule', {'n': i + 1}),
                suffixIcon: IconButton(
                  tooltip: Pure.serverWords('rules')['remove'] as String,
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
            label: Text(Pure.serverWords('rules')['add'] as String),
          ),
        ),
      ]),
    ),
  ));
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
                ? OverflowBar(alignment: MainAxisAlignment.end, overflowAlignment: OverflowBarAlignment.end, spacing: 8, overflowSpacing: 4, children: [
                    TextButton(onPressed: () => Navigator.pop(ctx, false), child: Text(w['not_now'] as String)),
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
          Flexible(child: Text(_w('tap_to_show'), style: TextStyle(color: Palette.muted, fontStyle: FontStyle.italic))),
        ]),
      ),
    ));
  }
}
