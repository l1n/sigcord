// Settings' "Reactions to your messages": where one notifies (docs/design/
// notifications.md, Reactions to your messages). The choices, their words
// and the rule are core's (engine/reaction_notes.rs), on this device only.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'store.dart';
import 'theme.dart';

class ReactionNotifyTile extends StatefulWidget {
  const ReactionNotifyTile({super.key, required this.store});
  final GuildStore store;

  @override
  State<ReactionNotifyTile> createState() => _ReactionNotifyTileState();
}

class _ReactionNotifyTileState extends State<ReactionNotifyTile> {
  /// {title, note, choices: [{id, label, on}]}.
  Json? _setting;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    final s = await widget.store.guild.call('reaction_notify').catchError((_) => null);
    if (mounted && s is Map) setState(() => _setting = s.cast<String, dynamic>());
  }

  List<Map> get _choices => (_setting!['choices'] as List).cast<Map>();
  Map get _on => _choices.firstWhere((c) => c['on'] == true, orElse: () => _choices.first);

  Future<void> _pick() async {
    final to = await showModalBottomSheet<String>(
      context: context,
      isScrollControlled: true,
      builder: (ctx) => SafeArea(
        child: SingleChildScrollView(
          padding: const EdgeInsets.symmetric(vertical: 8),
          child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 10, 16, 4),
              child: Text(_setting!['title'] as String, style: TextStyle(fontSize: 16, fontWeight: FontWeight.w800, color: Palette.header)),
            ),
            RadioGroup<String>(
              groupValue: _on['id'] as String,
              onChanged: (v) => Navigator.pop(ctx, v),
              child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: [
                for (final c in _choices) RadioListTile<String>(value: c['id'] as String, title: Text(c['label'] as String)),
              ]),
            ),
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 4, 16, 8),
              child: Text(_setting!['note'] as String, style: TextStyle(fontSize: 12, color: Palette.muted)),
            ),
          ]),
        ),
      ),
    );
    if (to == null) return;
    await widget.store.guild.call('set_reaction_notify', {'to': to}).catchError((_) => null);
    await _load();
  }

  @override
  Widget build(BuildContext context) => _setting == null
      ? const SizedBox.shrink()
      : ListTile(
          key: const ValueKey('reaction-notify'),
          leading: const Icon(Icons.add_reaction_outlined),
          title: Text(_setting!['title'] as String),
          subtitle: Text(_on['label'] as String),
          onTap: _pick,
        );
}
