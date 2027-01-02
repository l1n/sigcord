// Sending what may be more than a message (Pure.typedRuns): core runs a
// built-in "/" command (run_command, see DESIGN.md, Built-in slash commands)
// or a typed shortcut (docs/design/composing.md), or sends the text as
// typed. What's left is the app's: a notice, the question from core before
// a hard-to-undo one, or what to open.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'admin.dart' show showInvite;
import 'expressions.dart' show showGifPicker;
import 'mod_reason.dart' show confirmAsk;
import 'plain_group.dart' show showAddPeople;
import 'reply_privately.dart' show replyRef;
import 'store.dart';
import 'theme.dart';
import 'threads.dart' show openThread;
import 'pure.dart';

/// The newest of [shown] (oldest first), for run_command's `seen`: what a
/// typed shortcut acts on. Read as Send is pressed, before anything waits.
Json? newestSeen(List<Json> shown) {
  final m = shown.lastOrNull;
  return m == null ? null : {'author': m['author'], 'sent_at': m['sent_at'], 'deleted': m['deleted'] == true};
}

/// Send [text] (core runs it: Pure.typedRuns) in [group], in reply to the
/// reply showing, [seen] newest on screen. False if core refused it: the
/// composer puts it back to fix, and the reply stays. From a [thread]'s composer
/// ({server, id}), the [reply] is the one showing there.
Future<bool> runSlash(BuildContext context, GuildStore store, String group, String text, {bool confirmed = false, Json? reply, Json? seen, Json? thread}) async {
  final r = confirmed || thread != null ? reply : store.replyTo;
  Json? out;
  var ok = true;
  await store.run(() async {
    try {
      out = await store.guild.call('run_command', {
        'group': group,
        'text': text,
        'confirmed': confirmed,
        if (seen != null) 'seen': seen,
        if (thread != null) 'thread': thread,
        if (r != null) 'reply_to': replyRef(r),
      }) as Json?;
    } catch (_) {
      ok = false;
      rethrow;
    }
  });
  // /giphy only opens the picker: the GIF picked is the reply.
  final picks = (out?['open'] as Json?)?['what'] == 'gifs';
  if (ok && !picks && r != null && thread == null && identical(store.replyTo, r)) store.setReply(null);
  final o = out;
  if (o == null || !context.mounted) return ok;
  switch (o['kind']) {
    case 'done':
      store.showNotice(o['notice'] as String? ?? '');
    case 'confirm':
      if (await confirmAsk(context, store, o['confirm'] as Json) && context.mounted) {
        await runSlash(context, store, group, text, confirmed: true, reply: r, seen: seen, thread: thread);
      }
    case 'open':
      final open = (o['open'] as Json?) ?? const {};
      switch (open['what']) {
        case 'invite':
          // A plain group's Add people (only Home has them), else the
          // server's Invite People.
          store.isHome ? await showAddPeople(context, store, group) : await showInvite(context, store);
        case 'chat':
          await store.openGroup(open['group'] as String);
        case 'thread':
          final t = (await store.threads()).where((t) => t['id'] == open['id']).firstOrNull;
          if (t != null && context.mounted) await openThread(context, store, t);
        case 'gifs':
          await showGifPicker(context, store, query: open['query'] as String? ?? '');
      }
  }
  return ok;
}

/// A built-in command's mark in the popup, where a bot's avatar goes.
class BuiltinAvatar extends StatelessWidget {
  const BuiltinAvatar({super.key});
  @override
  Widget build(BuildContext context) => CircleAvatar(
        radius: 14,
        backgroundColor: Palette.accent,
        child: Text('/', style: TextStyle(fontWeight: FontWeight.w900, color: Palette.onAccent)),
      );
}

/// Beside a built-in command, as Discord labels its own.
class BuiltinBadge extends StatelessWidget {
  const BuiltinBadge({super.key});
  @override
  Widget build(BuildContext context) => Container(
        padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 1),
        decoration: BoxDecoration(color: Palette.divider, borderRadius: BorderRadius.circular(3)),
        child: Text(Pure.chat('bots', 'built_in'), style: TextStyle(fontSize: 10.5, fontWeight: FontWeight.w800, color: Palette.muted)),
      );
}
