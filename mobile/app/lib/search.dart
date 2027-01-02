// Message search: words and quoted phrases, plus from:, in:, has: and
// mentions:me, in one server or everywhere. guild-core does the matching.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'dms.dart';
import 'emoji.dart';
import 'pure.dart';
import 'rich.dart';
import 'screen_reader.dart' show Said;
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

  /// Core's filters for the chips, and its options for the help.
  final _options = Pure.searchOptions();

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
            // Core's words, the computer's too: "Search Night Owls", "Search Signal".
            hintText: Pure.searchPlaceholder(scope == null ? null : widget.scopeName),
            prefixIcon: const Icon(Icons.search),
            suffixIcon: q.text.isEmpty
                ? null
                : IconButton(
                    tooltip: Pure.chat('find', 'clear'),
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
        // As tall as its chips, which grow with their words.
        SingleChildScrollView(
          scrollDirection: Axis.horizontal,
          padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 7),
          child: Row(children: [
            if (widget.scope != null)
              Padding(
                padding: const EdgeInsets.only(right: 6),
                child: FilterChip(
                  materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
                  label: Text(scope == null ? Pure.chat('find', 'all_chats') : (widget.scopeName ?? Pure.chat('find', 'this_server'))),
                  selected: scope != null,
                  onSelected: (on) {
                    setState(() => scope = on ? widget.scope : null);
                    _run();
                  },
                ),
              ),
            for (final f in _options.filters)
              Padding(
                padding: const EdgeInsets.only(right: 6),
                child: ActionChip(materialTapTargetSize: MaterialTapTargetSize.shrinkWrap, label: Text(f), onPressed: () => _addFilter(f)),
              ),
          ]),
        ),
        if (busy) const LinearProgressIndicator(minHeight: 2),
        Expanded(
          child: h == null
              ? _Help(options: _options.options, scope: scope == null ? null : widget.scopeName)
              : h.isEmpty
                  ? const _NoResults()
                  : ListView.separated(
                      itemCount: h.length + 1,
                      separatorBuilder: (_, __) => const Divider(height: 1, indent: 16, endIndent: 16),
                      itemBuilder: (context, i) {
                        if (i == 0) {
                          return Padding(
                            padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
                            // Core's words, in the phone's heading case.
                            child: Text(Pure.capitals(Pure.searchCount(h.length)),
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
  const _Help({required this.options, required this.scope});
  final List<Map<String, dynamic>> options;

  /// The server searched, by name; null for all of Signal.
  final String? scope;
  @override
  Widget build(BuildContext context) => ListView(padding: const EdgeInsets.all(20), children: [
        Text(Pure.chat('find', 'options'), style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
        const SizedBox(height: 10),
        for (final o in options) _HelpRow(o['key'] as String, o['example'] as String),
        const SizedBox(height: 4),
        Text(Pure.searchScopeNote(scope), style: TextStyle(fontSize: 12, color: Palette.faint)),
      ]);
}

/// Nothing found, in core's words (the computer's too).
class _NoResults extends StatelessWidget {
  const _NoResults();
  @override
  Widget build(BuildContext context) => Center(
        child: Padding(
          padding: const EdgeInsets.all(32),
          child: Column(mainAxisSize: MainAxisSize.min, children: [
            Icon(Icons.search_off_rounded, size: 48, color: Palette.faint),
            const SizedBox(height: 10),
            Text(Pure.chatWords['no_results'] as String, style: TextStyle(fontWeight: FontWeight.w700, color: Palette.header)),
            const SizedBox(height: 4),
            Text(Pure.chatWords['no_results_note'] as String, textAlign: TextAlign.center, style: TextStyle(fontSize: 12.5, color: Palette.muted)),
          ]),
        ),
      );
}

/// An option as core words it: the filter, and what follows it.
class _HelpRow extends StatelessWidget {
  const _HelpRow(this.key_, this.example);
  final String key_;
  final String example;
  @override
  Widget build(BuildContext context) => Padding(
        padding: const EdgeInsets.only(bottom: 10),
        child: Text.rich(TextSpan(children: [
          TextSpan(text: key_, style: TextStyle(fontWeight: FontWeight.w700, color: Palette.header)),
          TextSpan(text: ' $example', style: TextStyle(color: Palette.muted)),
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
    Future<void> open() async {
      Navigator.of(context).pop();
      await store.openGroup(m['group'] as String, server: hit['server'] as String?);
    }

    return Said(Pure.said([Pure.spokenMessage(m), hit['title'] as String?]), onTap: open, child: InkWell(
      onTap: open,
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
                        ? WebhookName(store: store, name: webhook, tag: m['tag'])
                        : EmojiText(name,
                            store: store,
                            maxLines: 1,
                            style: TextStyle(fontWeight: FontWeight.w700, color: roleColor(m['author_color']) ?? Palette.header)),
                  ),
                  const SizedBox(width: 8),
                  Text(Pure.whenLabel(m['sent_at'] as int), style: TextStyle(fontSize: 11.5, color: Palette.muted)),
                ]),
                // The text (a poll's is its question, below), then core's
                // preview line, as the inbox draws (the computer's too).
                if (m['poll'] == null && spansOf(m).isNotEmpty)
                  MessageText(store: store, spans: spansOf(m), rightToLeft: rightToLeftOf(m), size: 18, maxLines: 4, groupMentions: ((m['group_mentions'] as List?) ?? const []).cast<Json>()),
                if (hit['preview'] case final String p)
                  EmojiText(p, store: store, maxLines: 2, overflow: TextOverflow.ellipsis, style: TextStyle(color: Palette.muted, fontStyle: FontStyle.italic)),
              ]),
            ),
          ]),
        ]),
      ),
    ));
  }
}
