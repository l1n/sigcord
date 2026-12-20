// Discord's inbox on the phone: recent messages that mention us, across
// every server and Signal chat, newest first. Opened from the "@" on the
// rail under Home, badged with the unread ones. guild-core finds them (its
// `inbox`), with the rule the mention badges count by: an @ of us, a role
// we have, @everyone or @here, or a reply to one of our messages (not in
// 1:1 chats). Jump opens the chat at the message and flashes it (jump.dart);
// Back from there returns to the chat we were in.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'dms.dart' show PersonAvatar;
import 'emoji.dart' show EmojiText;
import 'pure.dart';
import 'rich.dart' show MessageText, spansOf;
import 'special.dart' show specialSummary;
import 'store.dart';
import 'theme.dart';
import 'threads.dart' show ThreadScreen;
import 'webhook_avatar.dart' show WebhookAvatar, WebhookName;

/// guild-core, through the store's `guild.call` (faked in tests).
typedef InboxCall = Future<dynamic> Function(String method, [Map<String, dynamic> params]);

/// Unread mentions everywhere, as the rail's servers badge them: the "@"
/// button's count.
int inboxBadge(List<Json> servers) => servers.fold(0, (n, s) => n + ((s['mentions'] as int?) ?? 0));

/// Where a mention is: "#general · Night Owls", with its thread
/// ("#general › Plans · Night Owls"), or a Signal chat's name.
String inboxWhere(Json item) {
  final chat = item['chat'] as String? ?? '';
  final hash = const {'text', 'announcement', 'forum', 'media'}.contains(item['chat_kind']);
  final thread = item['thread_name'] as String? ?? '';
  final place = '${hash ? '#' : ''}$chat${thread.isEmpty ? '' : ' › $thread'}';
  final server = item['server_name'] as String? ?? '';
  return server.isEmpty ? place : '$place · $server';
}

/// Why it's here, when it isn't an @ of us by name.
String? mentionWhy(Json item) => switch (item['kind']) {
      'reply' => 'replied to you',
      'role' => 'your role',
      'everyone' => 'everyone',
      _ => null,
    };

/// Open the inbox; [onJumped] runs once a Jump has gone somewhere.
Future<void> showInbox(BuildContext context, GuildStore store, {VoidCallback? onJumped}) {
  // Held now: [context] may be a tray's, gone once the chat slides back.
  final nav = Navigator.of(context);
  return nav.push(MaterialPageRoute(
    builder: (ctx) => InboxScreen(
      call: store.guild.call,
      store: store,
      onJump: (item) async {
        Navigator.of(ctx).pop();
        await openMention(nav, store, item);
        onJumped?.call();
      },
    ),
  ));
}

/// Go to a mention: its chat, at the message, flashed. One in a thread
/// opens the thread over its channel, at the message.
Future<void> openMention(NavigatorState nav, GuildStore store, Json item) async {
  final m = item['message'] as Json;
  final group = m['group'] as String;
  final author = m['author'] as String;
  final at = m['sent_at'] as int;
  final server = item['server'] as String?;
  final thread = item['thread'] as String?;
  if (thread == null) return store.jumpToMessage(group, author, at, server: server);
  await store.jumpToChat(group, server: server);
  if (store.group != group || !nav.mounted) return;
  final t = (await store.threads(group: group)).where((t) => t['id'] == thread).firstOrNull;
  // Not awaited: the trays close now, not when the thread does.
  if (t != null && nav.mounted) unawaited(nav.push(MaterialPageRoute(builder: (_) => ThreadScreen(store: store, thread: t, flash: '$author:$at'))));
}

/// The rail's "@", under Home: the inbox, with the unread mentions' count.
class InboxRailButton extends StatelessWidget {
  const InboxRailButton({super.key, required this.store, this.onJumped});
  final GuildStore store;
  final VoidCallback? onJumped;

  @override
  Widget build(BuildContext context) {
    final n = inboxBadge(store.servers);
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 4),
      child: Center(
        child: Stack(clipBehavior: Clip.none, children: [
          Tooltip(
            message: 'Mentions',
            child: InkWell(
              key: const ValueKey('open-inbox'),
              customBorder: const CircleBorder(),
              onTap: () => showInbox(context, store, onJumped: onJumped),
              child: CircleAvatar(
                radius: 24,
                backgroundColor: Palette.sidebar,
                child: Icon(Icons.alternate_email_rounded, color: Palette.header),
              ),
            ),
          ),
          if (n > 0)
            Positioned(
              right: -4,
              bottom: -4,
              child: Container(
                padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 1),
                decoration: BoxDecoration(
                    color: Palette.dangerFill, borderRadius: BorderRadius.circular(10), border: Border.all(color: Palette.rail, width: 3)),
                child: Text(n > 99 ? '99+' : '$n', style: const TextStyle(fontSize: 11, fontWeight: FontWeight.w700, color: Colors.white)),
              ),
            ),
        ]),
      ),
    );
  }
}

class InboxScreen extends StatefulWidget {
  const InboxScreen({super.key, required this.call, required this.onJump, this.store});

  final InboxCall call;
  final void Function(Json item) onJump;

  /// For emoji, avatars and formatted text; plain text without one. Its
  /// badge changing (a new mention, one read elsewhere) reloads the list.
  final GuildStore? store;

  /// Mentions shown, newest first.
  static const limit = 100;

  @override
  State<InboxScreen> createState() => _InboxScreenState();
}

class _InboxScreenState extends State<InboxScreen> {
  List<Json>? items;
  bool busy = true;
  int _seq = 0;
  int _badge = 0;

  @override
  void initState() {
    super.initState();
    final store = widget.store;
    if (store != null) {
      _badge = inboxBadge(store.servers);
      store.addListener(_storeChanged);
    }
    _load();
  }

  @override
  void dispose() {
    widget.store?.removeListener(_storeChanged);
    super.dispose();
  }

  void _storeChanged() {
    final n = inboxBadge(widget.store!.servers);
    if (n == _badge) return;
    _badge = n;
    _load();
  }

  Future<void> _load() async {
    final seq = ++_seq;
    if (mounted && !busy) setState(() => busy = true);
    List<Json> found;
    try {
      found = ((await widget.call('inbox', {'limit': InboxScreen.limit})) as List).cast<Json>();
    } catch (_) {
      found = const [];
    }
    // Only the newest ask's answer counts.
    if (!mounted || seq != _seq) return;
    setState(() {
      items = found;
      busy = false;
    });
  }

  Future<void> _markAllRead() async {
    try {
      await widget.call('mark_inbox_read');
    } catch (_) {}
    await _load();
  }

  @override
  Widget build(BuildContext context) {
    final list = items;
    final unread = list?.any((it) => it['unread'] == true) ?? false;
    return Scaffold(
      appBar: AppBar(
        title: const Text('Mentions'),
        actions: [
          TextButton.icon(
            key: const ValueKey('inbox-mark-read'),
            onPressed: unread ? _markAllRead : null,
            icon: const Icon(Icons.done_all_rounded, size: 18),
            label: const Text('Mark all read'),
          ),
          const SizedBox(width: 8),
        ],
      ),
      body: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        if (busy) const LinearProgressIndicator(minHeight: 2),
        Expanded(
          child: list == null
              ? const SizedBox()
              : list.isEmpty
                  ? const _Empty()
                  : ListView.separated(
                      itemCount: list.length,
                      separatorBuilder: (_, __) => Divider(height: 1, color: Palette.divider),
                      itemBuilder: (context, i) => InboxRow(
                        key: ValueKey('inbox-row-$i'),
                        item: list[i],
                        store: widget.store,
                        onJump: () => widget.onJump(list[i]),
                      ),
                    ),
        ),
      ]),
    );
  }
}

class _Empty extends StatelessWidget {
  const _Empty();

  @override
  Widget build(BuildContext context) => Center(
        child: Padding(
          padding: const EdgeInsets.all(32),
          child: Column(mainAxisSize: MainAxisSize.min, children: [
            Icon(Icons.alternate_email_rounded, size: 48, color: Palette.faint),
            const SizedBox(height: 12),
            Text('No recent mentions', style: TextStyle(fontSize: 16, fontWeight: FontWeight.w700, color: Palette.header)),
            const SizedBox(height: 6),
            Text('When someone mentions you, a role you have or everyone, or replies to one of your messages, it shows up here.',
                textAlign: TextAlign.center, style: TextStyle(color: Palette.muted)),
          ]),
        ),
      );
}

/// One mention: where it is, who said it and when, what they said, and
/// Jump. Unread ones carry the mention tint and bar, as in the chat.
class InboxRow extends StatelessWidget {
  const InboxRow({super.key, required this.item, required this.onJump, this.store});
  final Json item;
  final VoidCallback onJump;
  final GuildStore? store;

  @override
  Widget build(BuildContext context) {
    final store = this.store;
    final m = item['message'] as Json;
    final unread = item['unread'] == true;
    final name = m['author_name'] as String? ?? '';
    final color = roleColor(m['author_color']);
    // A webhook or bridged author shows as in the chat, not as their host.
    final webhook = m['webhook'] as String?;
    final why = mentionWhy(item);
    Widget text(String s, TextStyle st) => store == null
        ? Text(s, maxLines: 1, overflow: TextOverflow.ellipsis, style: st)
        : EmojiText(s, store: store, maxLines: 1, overflow: TextOverflow.ellipsis, style: st);
    return Container(
      decoration: unread
          ? BoxDecoration(
              color: Palette.mentionBar.withAlpha(0x1A),
              border: Border(left: BorderSide(color: Palette.mentionBar, width: 2)),
            )
          : null,
      child: InkWell(
        onTap: onJump,
        child: Padding(
          padding: EdgeInsets.fromLTRB(unread ? 14 : 16, 10, 8, 10),
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
            Row(children: [
              Icon(_placeIcon(item), size: 14, color: Palette.muted),
              const SizedBox(width: 4),
              Expanded(
                child: text(inboxWhere(item),
                    TextStyle(fontSize: 12.5, color: unread ? Palette.header : Palette.muted, fontWeight: unread ? FontWeight.w700 : FontWeight.w500)),
              ),
              if (why != null) Padding(padding: const EdgeInsets.only(left: 6), child: Text(why, style: TextStyle(fontSize: 11.5, color: Palette.muted))),
              if (unread)
                Container(
                  key: const ValueKey('inbox-unread'),
                  margin: const EdgeInsets.only(left: 8, right: 8),
                  width: 8,
                  height: 8,
                  decoration: BoxDecoration(color: Palette.dangerFill, shape: BoxShape.circle),
                ),
            ]),
            const SizedBox(height: 6),
            Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
              if (webhook != null && store != null)
                WebhookAvatar(store: store, name: webhook, picture: m['webhook_avatar'] as Json?, radius: 16)
              else if (webhook != null)
                CircleAvatar(radius: 16, backgroundColor: avatarColor('webhook:$webhook'), child: Text(initialOf(webhook)))
              else if (store != null)
                PersonAvatar(store: store, name: name, seed: m['author'] as String? ?? '', radius: 16)
              else
                CircleAvatar(radius: 16, backgroundColor: avatarColor(m['author'] as String? ?? name), child: Text(initialOf(name))),
              const SizedBox(width: 10),
              Expanded(
                child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                  Row(children: [
                    Flexible(
                        child: webhook != null
                            ? WebhookName(store: store, name: webhook)
                            : text(name, TextStyle(fontWeight: FontWeight.w700, color: color ?? Palette.header))),
                    const SizedBox(width: 8),
                    Text(Pure.whenLabel(m['sent_at'] as int? ?? 0), style: TextStyle(fontSize: 11.5, color: Palette.muted)),
                  ]),
                  _body(m, store),
                ]),
              ),
              TextButton(
                key: const ValueKey('inbox-jump'),
                onPressed: onJump,
                style: TextButton.styleFrom(visualDensity: VisualDensity.compact),
                child: const Text('Jump'),
              ),
            ]),
          ]),
        ),
      ),
    );
  }

  static Widget _body(Json m, GuildStore? store) {
    if (m['deleted'] == true) return Text('This message was deleted.', style: TextStyle(color: Palette.muted, fontStyle: FontStyle.italic));
    final poll = m['poll'] as Json?;
    if (poll != null) {
      return Row(children: [
        Icon(Icons.poll_outlined, size: 18, color: Palette.muted),
        const SizedBox(width: 6),
        Expanded(child: Text('${poll['question']}', maxLines: 2, overflow: TextOverflow.ellipsis, style: TextStyle(color: Palette.text))),
      ]);
    }
    final spans = spansOf(m);
    if (store != null && spans.isNotEmpty) return MessageText(store: store, spans: spans, size: 18, maxLines: 4, groupMentions: ((m['group_mentions'] as List?) ?? const []).cast<Json>());
    final body = m['body'] as String? ?? '';
    if (body.trim().isNotEmpty) return Text(body, maxLines: 4, overflow: TextOverflow.ellipsis, style: TextStyle(color: Palette.text));
    final special = specialSummary(m);
    if (special != null) return Text(special, maxLines: 2, overflow: TextOverflow.ellipsis, style: TextStyle(color: Palette.muted, fontStyle: FontStyle.italic));
    if (m['sticker'] != null) return Text('Sticker', style: TextStyle(color: Palette.muted, fontStyle: FontStyle.italic));
    if (((m['attachments'] as List?) ?? const []).isNotEmpty) {
      return Text('Attachment', style: TextStyle(color: Palette.muted, fontStyle: FontStyle.italic));
    }
    return const SizedBox();
  }

  static IconData _placeIcon(Json item) {
    if (item['thread'] != null) return Icons.forum_outlined;
    return switch (item['chat_kind']) {
      'dm' => Icons.person_rounded,
      'group' => Icons.group_rounded,
      'announcement' => Icons.campaign_rounded,
      'forum' => Icons.forum_rounded,
      'media' => Icons.perm_media_rounded,
      'voice' => Icons.volume_up_rounded,
      'stage' => Icons.podcasts_rounded,
      _ => Icons.tag,
    };
  }
}
