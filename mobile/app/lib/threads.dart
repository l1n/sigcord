// Threads: a named side conversation on a message in a server channel.
// Replies are Signal replies to the root (so plain Signal shows them as
// quotes); guild-core keeps them out of the channel and lists them here.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'emoji.dart';
import 'forum.dart';
import 'jump.dart';
import 'messages.dart';
import 'pure.dart';
import 'store.dart';
import 'swipe_reply.dart';
import 'theme.dart';
import 'webhook_avatar.dart' show replyName;

/// "🧵 name · N messages" under a thread's root.
class ThreadChip extends StatelessWidget {
  const ThreadChip({super.key, required this.store, required this.thread});
  final GuildStore store;
  final Json thread;

  @override
  Widget build(BuildContext context) {
    final n = (thread['count'] as int?) ?? 0;
    return Padding(
      padding: const EdgeInsets.only(top: 6),
      child: Material(
        color: Palette.sidebar,
        borderRadius: BorderRadius.circular(6),
        child: InkWell(
          borderRadius: BorderRadius.circular(6),
          onTap: () => openThread(context, store, thread),
          child: Container(
            constraints: const BoxConstraints(maxWidth: 340),
            padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 7),
            decoration: BoxDecoration(borderRadius: BorderRadius.circular(6), border: Border.all(color: Palette.rail)),
            child: Row(mainAxisSize: MainAxisSize.min, children: [
              Icon(Icons.forum_outlined, size: 16, color: Palette.muted),
              const SizedBox(width: 6),
              Flexible(
                child: EmojiText(thread['name'] as String? ?? '',
                    store: store,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(fontWeight: FontWeight.w700, color: Palette.header)),
              ),
              Text(' · $n ${n == 1 ? 'message' : 'messages'}', style: TextStyle(color: linkBlue, fontWeight: FontWeight.w600)),
              if (thread['archived'] == true) ...[
                const SizedBox(width: 6),
                Icon(Icons.inventory_2_outlined, size: 14, color: Palette.muted),
              ],
              Icon(Icons.chevron_right, size: 18, color: Palette.muted),
            ]),
          ),
        ),
      ),
    );
  }
}

Color get linkBlue => Palette.link;

Future<void> openThread(BuildContext context, GuildStore store, Json thread) =>
    Navigator.of(context).push(MaterialPageRoute(builder: (_) => ThreadScreen(store: store, thread: thread)));

/// Name a new thread on [msg] and open it.
Future<void> startThread(BuildContext context, GuildStore store, Json msg) async {
  final body = (msg['body'] as String? ?? '').replaceAll('\n', ' ').trim();
  final name = TextEditingController(text: body.length > 40 ? '${body.substring(0, 40).trim()}…' : body);
  name.selection = TextSelection(baseOffset: 0, extentOffset: name.text.length);
  final ok = await showDialog<bool>(
    context: context,
    builder: (ctx) => StatefulBuilder(
      builder: (ctx, set) => AlertDialog(
        title: const Text('Create thread'),
        content: TextField(
          controller: name,
          autofocus: true,
          maxLength: 100,
          decoration: const InputDecoration(labelText: 'Thread name'),
          onChanged: (_) => set(() {}),
          onSubmitted: (_) => Navigator.pop(ctx, true),
        ),
        actions: [
          TextButton(onPressed: () => Navigator.pop(ctx, false), child: const Text('Cancel')),
          FilledButton(onPressed: name.text.trim().isEmpty ? null : () => Navigator.pop(ctx, true), child: const Text('Create')),
        ],
      ),
    ),
  );
  if (ok != true || name.text.trim().isEmpty) return;
  String? id;
  await store.run(() async {
    id = await store.guild.call('create_thread', {
      'group': msg['group'],
      'author': msg['author'],
      'sent_at': msg['sent_at'],
      'name': name.text.trim(),
    }) as String;
    await store.reload();
  });
  if (id == null || !context.mounted) return;
  final threads = await store.threads();
  final t = threads.where((t) => t['id'] == id).firstOrNull;
  if (t != null && context.mounted) await openThread(context, store, t);
}

/// A channel's threads, from the header.
Future<void> showThreads(BuildContext context, GuildStore store) async {
  final threads = await store.threads();
  if (!context.mounted) return;
  final active = threads.where((t) => t['archived'] != true).toList();
  final archived = threads.where((t) => t['archived'] == true).toList();
  await showModalBottomSheet<void>(
    context: context,
    isScrollControlled: true,
    builder: (ctx) => SafeArea(
      child: SizedBox(
        height: MediaQuery.sizeOf(ctx).height * 0.6,
        child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 16, 16, 8),
            child: Row(children: [
              Icon(Icons.forum_outlined, color: Palette.muted),
              const SizedBox(width: 8),
              Expanded(
                child: EmojiText('Threads in #${store.channel?['name'] ?? ''}',
                    store: store, style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
              ),
            ]),
          ),
          const Divider(height: 1),
          Expanded(
            child: threads.isEmpty
                ? Center(
                    child: Padding(
                      padding: const EdgeInsets.all(24),
                      child: Text('No threads yet. Long-press a message and choose Create thread.',
                          textAlign: TextAlign.center, style: TextStyle(color: Palette.muted)),
                    ),
                  )
                : ListView(children: [
                    for (final (title, list) in [('ACTIVE', active), ('ARCHIVED', archived)])
                      if (list.isNotEmpty) ...[
                        Padding(
                          padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
                          child: Text('$title — ${list.length}',
                              style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
                        ),
                        for (final t in list)
                          ListTile(
                            leading: const Icon(Icons.forum_outlined),
                            title: EmojiText(t['name'] as String? ?? '', store: store, style: const TextStyle(fontWeight: FontWeight.w600)),
                            subtitle: EmojiText(
                              '${t['count']} ${t['count'] == 1 ? 'message' : 'messages'} · started by ${t['created_by_name']}'
                              '${(t['last_at'] as int? ?? 0) > 0 ? ' · ${Pure.whenLabel(t['last_at'] as int)}' : ''}',
                              store: store,
                              style: TextStyle(fontSize: 12.5, color: Palette.muted),
                            ),
                            onTap: () {
                              Navigator.pop(ctx);
                              openThread(context, store, t);
                            },
                          ),
                      ],
                  ]),
          ),
        ]),
      ),
    ),
  );
}

class ThreadScreen extends StatefulWidget {
  const ThreadScreen({super.key, required this.store, required this.thread, this.flash});
  final GuildStore store;
  final Json thread;

  /// A message to show and flash once the thread loads (the inbox's Jump).
  final String? flash;
  @override
  State<ThreadScreen> createState() => _ThreadScreenState();
}

class _ThreadScreenState extends State<ThreadScreen> {
  GuildStore get store => widget.store;
  late Json thread = widget.thread;
  List<Json>? msgs;
  Json? replyTo;

  /// Ours, being edited in this composer (Edit, as in the channel's).
  Json? editing;
  final text = TextEditingController();
  StreamSubscription<Json>? _sub;
  bool _loading = false;
  bool _again = false;

  /// Jumps to a reply's original (oldest first, as the thread reads).
  final _jumps = ChatJumps(reverse: false);

  String get server => store.serverId ?? '';

  @override
  void initState() {
    super.initState();
    // For the quick switcher's recents (core's), as the desktop's thread panel.
    store.guild.call('note_visit', {'key': thread['id']}).catchError((_) => null);
    _load();
    // Reload on changes to the thread's channel (new replies, reactions).
    _sub = store.guild.changes.listen((c) {
      if ((c['type'] == 'messages' && c['group'] == thread['group']) || c['type'] == 'members' || c['type'] == 'servers') _load();
    });
    text.addListener(() => setState(() {}));
  }

  @override
  void dispose() {
    _jumps.dispose();
    _sub?.cancel();
    text.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    if (_loading) {
      _again = true;
      return;
    }
    _loading = true;
    try {
      final m = ((await store.guild.call('thread_messages', {'server': server, 'id': thread['id']})) as List).cast<Json>();
      final t = (await store.threads(group: thread['group'] as String)).where((x) => x['id'] == thread['id']).firstOrNull;
      if (!mounted) return;
      // A post of ours that never went, deleted: its thread went with it.
      if (t == null && thread['sending'] != null) {
        Navigator.of(context).maybePop();
        return;
      }
      setState(() {
        msgs = m;
        if (t != null) thread = t;
      });
    } catch (e) {
      if (mounted) setState(() => msgs ??= []);
    } finally {
      _loading = false;
      if (_again) {
        _again = false;
        _load();
      }
    }
  }

  void _startEdit(Json m) => setState(() {
        editing = m;
        replyTo = null;
        text.text = m['source'] as String? ?? m['body'] as String? ?? '';
      });

  void _cancelEdit() => setState(() {
        editing = null;
        text.clear();
      });

  Future<void> _send() async {
    final t = text.text.trim();
    if (t.isEmpty) return;
    final e = editing;
    if (e != null) {
      _cancelEdit();
      // Unchanged: nothing to send. Core refuses what can't be edited.
      if (t != (e['source'] as String? ?? e['body'])) {
        await store.run(() => store.guild.call('edit', {'group': e['group'], 'sent_at': e['sent_at'], 'text': t}));
      }
      await _load();
      return;
    }
    final r = replyTo;
    text.clear();
    setState(() => replyTo = null);
    // Shows at once; a failure stays in the thread to retry (sending.dart).
    await store.run(() => store.guild.call('start_in_thread', {
          'server': server,
          'id': thread['id'],
          'text': t,
          if (r != null) ...{
            'group': thread['group'],
            'reply_to': {'author': r['author'], 'sent_at': r['sent_at']},
          },
        }));
    await _load();
  }

  Future<void> _menu() async {
    final archived = thread['archived'] == true;
    final forumTags = ((store.allChannels.where((c) => c['group'] == thread['group']).firstOrNull?['tags'] as List?) ?? []).cast<String>();
    final pick = await showModalBottomSheet<String>(
      context: context,
      builder: (ctx) => SafeArea(
        child: Column(mainAxisSize: MainAxisSize.min, children: [
          if (forumTags.isNotEmpty)
            ListTile(leading: const Icon(Icons.sell_outlined), title: const Text('Edit tags'), onTap: () => Navigator.pop(ctx, 'tags')),
          ListTile(leading: const Icon(Icons.edit_rounded), title: const Text('Rename thread'), onTap: () => Navigator.pop(ctx, 'rename')),
          ListTile(
            leading: Icon(archived ? Icons.unarchive_outlined : Icons.inventory_2_outlined),
            title: Text(archived ? 'Unarchive thread' : 'Archive thread'),
            subtitle: archived ? null : const Text('Hidden from the active list; it can still be read'),
            onTap: () => Navigator.pop(ctx, 'archive'),
          ),
          ListTile(
            leading: Icon(Icons.delete_outline_rounded, color: Palette.danger),
            title: Text('Delete thread', style: TextStyle(color: Palette.danger)),
            subtitle: const Text('Its messages stay in Signal as replies'),
            onTap: () => Navigator.pop(ctx, 'delete'),
          ),
        ]),
      ),
    );
    if (pick == null || !mounted) return;
    switch (pick) {
      case 'tags':
        var picked = ((thread['tags'] as List?) ?? []).cast<String>().toSet();
        final ok = await showDialog<bool>(
          context: context,
          builder: (ctx) => StatefulBuilder(
            builder: (ctx, set) => AlertDialog(
              title: const Text('Post tags'),
              content: TagPicker(store: store, all: forumTags, picked: picked, onChanged: (v) => set(() => picked = v)),
              actions: [
                TextButton(onPressed: () => Navigator.pop(ctx, false), child: const Text('Cancel')),
                FilledButton(onPressed: () => Navigator.pop(ctx, true), child: const Text('Save')),
              ],
            ),
          ),
        );
        if (ok == true) {
          await store.run(() => store.guild.call('set_thread_tags', {
                'server': server,
                'id': thread['id'],
                'tags': [
                  for (final t in forumTags)
                    if (picked.contains(t)) t
                ]
              }));
        }
      case 'rename':
        final c = TextEditingController(text: thread['name'] as String? ?? '');
        final name = await showDialog<String>(
          context: context,
          builder: (ctx) => AlertDialog(
            title: const Text('Rename thread'),
            content: TextField(controller: c, autofocus: true, maxLength: 100, onSubmitted: (v) => Navigator.pop(ctx, v)),
            actions: [
              TextButton(onPressed: () => Navigator.pop(ctx), child: const Text('Cancel')),
              FilledButton(onPressed: () => Navigator.pop(ctx, c.text), child: const Text('Save')),
            ],
          ),
        );
        if (name != null && name.trim().isNotEmpty) {
          await store.run(() => store.guild.call('edit_thread', {'server': server, 'id': thread['id'], 'name': name.trim()}));
        }
      case 'archive':
        await store.run(() => store.guild.call('edit_thread', {'server': server, 'id': thread['id'], 'archived': !archived}));
      case 'delete':
        await store.run(() => store.guild.call('delete_thread', {'server': server, 'id': thread['id']}));
        await store.reload();
        if (mounted) Navigator.of(context).pop();
        return;
    }
    await store.reload();
    await _load();
  }

  @override
  Widget build(BuildContext context) {
    final m = msgs;
    final channel = store.allChannels.where((c) => c['group'] == thread['group']).firstOrNull;
    // A post of ours not sent yet: nobody else has it to reply to.
    final pending = thread['sending'] != null;
    final canReply = !pending && thread['archived'] != true && channel?['can_send'] != false;
    return Scaffold(
      appBar: AppBar(
        titleSpacing: 0,
        title: Row(children: [
          Icon(Icons.forum_outlined, color: Palette.muted, size: 22),
          const SizedBox(width: 8),
          Expanded(
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
              EmojiText(thread['name'] as String? ?? '',
                  store: store,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: const TextStyle(fontSize: 17, fontWeight: FontWeight.w700)),
              EmojiText('#${channel?['name'] ?? ''}${thread['archived'] == true ? ' · archived' : ''}',
                  store: store, maxLines: 1, style: TextStyle(fontSize: 12, color: Palette.muted)),
            ]),
          ),
        ]),
        actions: [
          if (thread['can_manage'] == true) IconButton(tooltip: 'Thread options', icon: const Icon(Icons.more_vert), onPressed: _menu),
        ],
      ),
      body: Column(children: [
        if (((thread['tags'] as List?) ?? []).isNotEmpty)
          Container(
            width: double.infinity,
            padding: const EdgeInsets.fromLTRB(16, 8, 16, 0),
            child: Wrap(spacing: 4, runSpacing: 4, children: [
              for (final t in (thread['tags'] as List).cast<String>()) TagPill(store: store, tag: t),
            ]),
          ),
        Expanded(
          child: m == null
              ? const Center(child: CircularProgressIndicator())
              // A reply's quote jumps to its original here too (jump.dart).
              : JumpList(
                  jumps: _jumps,
                  messages: m,
                  visit: widget.flash == null ? null : 'jump',
                  jumpTo: widget.flash,
                  present: false,
                  padding: const EdgeInsets.only(top: 8, bottom: 8),
                  end: m.length == 1
                      ? Padding(
                          padding: const EdgeInsets.all(24),
                          child: Text('No replies yet. Start the conversation.',
                              textAlign: TextAlign.center, style: TextStyle(color: Palette.muted)),
                        )
                      : null,
                  row: (context, i) {
                    // Core leaves out replies' quotes of the root (they say
                    // so by being here) and groups as a channel does.
                    final msg = m[i];
                    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                      SwipeToReply(
                        enabled: canReply && msg['deleted'] != true && msg['ephemeral'] != true && msg['call'] == null,
                        onReply: () => setState(() => replyTo = msg),
                        child: MessageTile(
                            store: store,
                            msg: msg,
                            grouped: msg['grouped'] == true,
                            inThread: true,
                            onEdit: _startEdit,
                            onReply: (r) => setState(() => replyTo = r),
                            onQuote: (q) => _jumps.toOriginal(q)),
                      ),
                      if (i == 0) const Padding(padding: EdgeInsets.fromLTRB(16, 10, 16, 2), child: Divider()),
                    ]);
                  },
                ),
        ),
        if (editing != null)
          Container(
            key: const ValueKey('thread-editing'),
            color: Palette.sidebar,
            padding: const EdgeInsets.fromLTRB(16, 6, 4, 6),
            child: Row(children: [
              Icon(Icons.edit_rounded, size: 16, color: Palette.blurple),
              const SizedBox(width: 8),
              Expanded(child: Text('Editing message', style: TextStyle(color: Palette.muted))),
              IconButton(tooltip: 'Cancel edit', icon: const Icon(Icons.close, size: 18), onPressed: _cancelEdit),
            ]),
          ),
        if (replyTo != null)
          Container(
            color: Palette.sidebar,
            padding: const EdgeInsets.fromLTRB(16, 6, 4, 6),
            child: Row(children: [
              Text('Replying to ', style: TextStyle(color: Palette.muted)),
              Expanded(
                  child: EmojiText(replyName(replyTo!),
                      store: store, style: const TextStyle(fontWeight: FontWeight.w700))),
              IconButton(icon: const Icon(Icons.close, size: 18), onPressed: () => setState(() => replyTo = null)),
            ]),
          ),
        SafeArea(
          top: false,
          child: Padding(
            padding: const EdgeInsets.fromLTRB(12, 4, 8, 8),
            child: Row(children: [
              Expanded(
                child: TextField(
                  controller: text,
                  minLines: 1,
                  maxLines: 5,
                  enabled: canReply || editing != null,
                  textInputAction: TextInputAction.send,
                  onSubmitted: (_) => _send(),
                  decoration: InputDecoration(
                    isDense: true,
                    fillColor: Palette.input,
                    contentPadding: const EdgeInsets.symmetric(horizontal: 14, vertical: 12),
                    hintText: pending
                        ? (thread['sending']?['posted'] == true ? 'Replies open once its thread is made' : 'Replies open once the post is sent')
                        : thread['archived'] == true
                            ? 'This thread is archived'
                            : 'Message ${thread['name']}',
                    hintStyle: TextStyle(color: Palette.muted),
                    border: fieldBorder(22),
                    enabledBorder: fieldBorder(22),
                    focusedBorder: fieldBorder(22),
                  ),
                ),
              ),
              IconButton(
                tooltip: editing != null ? 'Save edit' : 'Send',
                onPressed: text.text.trim().isEmpty ? null : _send,
                icon: Icon(editing != null ? Icons.check_circle_rounded : Icons.send_rounded,
                    color: text.text.trim().isEmpty ? Palette.muted : Palette.blurple),
              ),
            ]),
          ),
        ),
      ]),
    );
  }
}
