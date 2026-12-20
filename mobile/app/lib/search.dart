// Message search: words and quoted phrases, plus from:, in:, has: and
// mentions:me, in one server or everywhere. guild-core does the matching.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'dms.dart';
import 'emoji.dart';
import 'pure.dart';
import 'rich.dart';
import 'special.dart' show specialSummary;
import 'store.dart';
import 'theme.dart';
import 'webhook_avatar.dart';

/// Search [scope] (a server id), or everything with null.
Future<void> openSearch(BuildContext context, GuildStore store, {String? scope, String? scopeName}) =>
    Navigator.of(context).push(MaterialPageRoute(builder: (_) => SearchScreen(store: store, scope: scope, scopeName: scopeName)));

class SearchScreen extends StatefulWidget {
  const SearchScreen({super.key, required this.store, this.scope, this.scopeName, this.initial = ''});
  final GuildStore store;
  final String? scope;
  final String? scopeName;
  final String initial;
  @override
  State<SearchScreen> createState() => _SearchScreenState();
}

class _SearchScreenState extends State<SearchScreen> {
  late final q = TextEditingController(text: widget.initial);
  late String? scope = widget.scope;
  List<Json>? hits;
  bool busy = false;
  Timer? _debounce;
  int _seq = 0;

  static const _filters = ['from:', 'in:', 'has:file', 'has:image', 'has:link', 'has:poll', 'has:sticker', 'mentions:me'];

  @override
  void initState() {
    super.initState();
    if (widget.initial.isNotEmpty) _run();
  }

  @override
  void dispose() {
    _debounce?.cancel();
    q.dispose();
    super.dispose();
  }

  void _changed() {
    _debounce?.cancel();
    _debounce = Timer(const Duration(milliseconds: 250), _run);
    setState(() {});
  }

  Future<void> _run() async {
    final text = q.text.trim();
    if (text.isEmpty) {
      setState(() => hits = null);
      return;
    }
    final seq = ++_seq;
    setState(() => busy = true);
    try {
      final r = await widget.store.search(text, scope);
      if (seq == _seq && mounted) setState(() => hits = r);
    } catch (e) {
      if (seq == _seq && mounted) setState(() => hits = []);
    } finally {
      if (seq == _seq && mounted) setState(() => busy = false);
    }
  }

  void _addFilter(String f) {
    final t = q.text;
    final sep = t.isEmpty || t.endsWith(' ') ? '' : ' ';
    final next = '$t$sep$f${f.endsWith(':') ? '' : ' '}';
    q.value = TextEditingValue(text: next, selection: TextSelection.collapsed(offset: next.length));
    _changed();
  }

  @override
  Widget build(BuildContext context) {
    final store = widget.store;
    final h = hits;
    return Scaffold(
      appBar: AppBar(
        titleSpacing: 0,
        title: TextField(
          controller: q,
          autofocus: widget.initial.isEmpty,
          textInputAction: TextInputAction.search,
          onChanged: (_) => _changed(),
          onSubmitted: (_) => _run(),
          decoration: InputDecoration(
            isDense: true,
            hintText: scope == null ? 'Search everywhere' : 'Search ${widget.scopeName ?? 'this server'}',
            prefixIcon: const Icon(Icons.search),
            suffixIcon: q.text.isEmpty
                ? null
                : IconButton(
                    tooltip: 'Clear',
                    icon: const Icon(Icons.close),
                    onPressed: () {
                      q.clear();
                      _changed();
                    }),
          ),
        ),
        actions: const [SizedBox(width: 12)],
      ),
      body: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        SizedBox(
          height: 46,
          child: ListView(scrollDirection: Axis.horizontal, padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 6), children: [
            if (widget.scope != null)
              Padding(
                padding: const EdgeInsets.only(right: 6),
                child: FilterChip(
                  label: Text(scope == null ? 'Everywhere' : (widget.scopeName ?? 'This server')),
                  selected: scope != null,
                  onSelected: (on) {
                    setState(() => scope = on ? widget.scope : null);
                    _run();
                  },
                ),
              ),
            for (final f in _filters)
              Padding(
                padding: const EdgeInsets.only(right: 6),
                child: ActionChip(label: Text(f), onPressed: () => _addFilter(f)),
              ),
          ]),
        ),
        if (busy) const LinearProgressIndicator(minHeight: 2),
        Expanded(
          child: h == null
              ? const _Help()
              : h.isEmpty
                  ? Center(child: Text('No messages match.', style: TextStyle(color: Palette.muted)))
                  : ListView.separated(
                      itemCount: h.length + 1,
                      separatorBuilder: (_, __) => const Divider(height: 1, indent: 16, endIndent: 16),
                      itemBuilder: (context, i) {
                        if (i == 0) {
                          return Padding(
                            padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
                            // Core's words, in the phone's heading case.
                            child: Text(Pure.searchCount(h.length).toUpperCase(),
                                style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
                          );
                        }
                        return SearchHitRow(store: store, hit: h[i - 1]);
                      },
                    ),
        ),
      ]),
    );
  }
}

class _Help extends StatelessWidget {
  const _Help();
  @override
  Widget build(BuildContext context) => ListView(padding: const EdgeInsets.all(20), children: [
        Text('SEARCH OPTIONS', style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
        const SizedBox(height: 10),
        const _HelpRow('from:', 'ada', 'messages by someone'),
        const _HelpRow('in:', 'general', 'in a channel or chat'),
        const _HelpRow('has:', 'file · image · link · poll · sticker', 'messages with one'),
        const _HelpRow('mentions:', 'me', 'messages that mention you'),
        const _HelpRow('"', 'exact phrase"', 'words in this order'),
      ]);
}

class _HelpRow extends StatelessWidget {
  const _HelpRow(this.key_, this.example, this.what);
  final String key_;
  final String example;
  final String what;
  @override
  Widget build(BuildContext context) => Padding(
        padding: const EdgeInsets.only(bottom: 10),
        child: Text.rich(TextSpan(children: [
          TextSpan(text: key_, style: TextStyle(fontWeight: FontWeight.w700, color: Palette.header)),
          TextSpan(text: example, style: TextStyle(color: Palette.text)),
          TextSpan(text: '  $what', style: TextStyle(color: Palette.muted)),
        ])),
      );
}

/// A result: where, who, when, and the message.
class SearchHitRow extends StatelessWidget {
  const SearchHitRow({super.key, required this.store, required this.hit});
  final GuildStore store;
  final Json hit;

  @override
  Widget build(BuildContext context) {
    final m = hit['message'] as Json;
    final name = m['author_name'] as String? ?? '';
    // A webhook or bridged author shows as in the chat: their name, picture
    // and APP tag, not their host's.
    final webhook = m['webhook'] as String?;
    return InkWell(
      onTap: () async {
        Navigator.of(context).pop();
        await store.openGroup(m['group'] as String, server: hit['server'] as String?);
      },
      child: Padding(
        padding: const EdgeInsets.fromLTRB(16, 10, 16, 10),
        child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          Row(children: [
            // Server channels have a server; Signal chats don't.
            Icon(hit['server'] != null ? Icons.tag : Icons.chat_bubble_outline_rounded, size: 14, color: Palette.muted),
            const SizedBox(width: 3),
            Expanded(
              child: EmojiText(hit['title'] as String? ?? '',
                  store: store, maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 12.5, color: Palette.muted)),
            ),
          ]),
          const SizedBox(height: 6),
          Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
            webhook != null
                ? WebhookAvatar(store: store, name: webhook, picture: m['webhook_avatar'] as Json?, radius: 16)
                : PersonAvatar(store: store, name: name, seed: m['author'] as String? ?? '', radius: 16),
            const SizedBox(width: 10),
            Expanded(
              child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                Row(children: [
                  Flexible(
                    child: webhook != null
                        ? WebhookName(store: store, name: webhook)
                        : EmojiText(name,
                            store: store,
                            maxLines: 1,
                            style: TextStyle(fontWeight: FontWeight.w700, color: roleColor(m['author_color']) ?? Palette.header)),
                  ),
                  const SizedBox(width: 8),
                  Text(Pure.whenLabel(m['sent_at'] as int), style: TextStyle(fontSize: 11.5, color: Palette.muted)),
                ]),
                if (m['poll'] != null)
                  Row(children: [
                    Icon(Icons.poll_outlined, size: 18, color: Palette.muted),
                    const SizedBox(width: 6),
                    Expanded(child: EmojiText('${(m['poll'] as Json)['question']}', store: store)),
                  ])
                else if (spansOf(m).isNotEmpty)
                  MessageText(store: store, spans: spansOf(m), size: 18, maxLines: 4, groupMentions: ((m['group_mentions'] as List?) ?? const []).cast<Json>())
                else if (specialSummary(m) case final s?)
                  Text(s, maxLines: 2, overflow: TextOverflow.ellipsis, style: TextStyle(color: Palette.muted, fontStyle: FontStyle.italic))
                else if (((m['attachments'] as List?) ?? []).isNotEmpty)
                  Text('Attachment', style: TextStyle(color: Palette.muted, fontStyle: FontStyle.italic)),
              ]),
            ),
          ]),
        ]),
      ),
    );
  }
}
