// Replying privately on the phone (docs/design/private-replies.md): a group's
// message answered in our 1:1 chat with who wrote it, where core's
// `can_reply_privately` says. And which message a reply names.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'inbox.dart' show openMention;
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

/// [r] as the message a send answers. Its chat goes with it: a private
/// reply's isn't the one it's sent to.
Json replyRef(Json r) => {if (r['group'] != null) 'group': r['group'], 'author': r['author'], 'sent_at': r['sent_at']};

/// Opens the chat with [msg]'s author (Back returns here), answering it.
Future<void> replyPrivately(NavigatorState nav, GuildStore store, Json msg) async {
  nav.popUntil((r) => r.isFirst);
  await store.openDm(msg['author'] as String, jump: true);
  // It may not have opened (said already).
  if (store.group != msg['group']) store.setReply(msg);
}

/// In a message's sheet, under Reply.
Widget replyPrivatelyTile(BuildContext context, BuildContext sheet, GuildStore store, Json msg) => ListTile(
      key: const ValueKey('reply-privately'),
      leading: const Icon(Icons.reply_all_rounded),
      title: Text(Pure.chatWords['reply_privately'] as String),
      onTap: () {
        final nav = Navigator.of(context);
        Navigator.pop(sheet);
        unawaited(replyPrivately(nav, store, msg));
      },
    );

/// After a quoted name: the chat it's from, if it's another.
List<Widget> quotedFrom(Json quote) => [
      if (quote['from'] case {'name': final String name}) ...[
        const SizedBox(width: 4),
        ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 140),
          child: Text(name, key: const ValueKey('quote-from'), maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 13, color: Palette.faint)),
        ),
      ],
    ];

/// Goes to a private reply's original, in its chat; false if [quote] is of
/// this chat.
bool openQuotedIn(BuildContext context, GuildStore store, Json quote) {
  final from = quote['from'];
  if (from is! Map) return false;
  final message = {'group': from['group'], 'author': quote['author'], 'sent_at': quote['sent_at']};
  unawaited(openMention(Navigator.of(context), store, {'message': message, 'server': from['server'], 'thread': from['thread']}));
  return true;
}
