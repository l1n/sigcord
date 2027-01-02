// Over a box while we reply, the chat's or a thread's: to whom and what, in
// core's words (guild_core::chat_pages::composer::replying), and the way out
// of it. It said only to whom.
// ignore: deprecated_member_use
import 'package:flutter/material.dart';

import 'bold_line.dart';
import 'emoji.dart';
import 'name_tag.dart';
import 'pure.dart';
import 'store.dart';
import 'theme.dart';
import 'webhook_avatar.dart' show replyName;

/// What stands for [msg] in a line somewhere else: its text, with what's
/// behind a spoiler covered, or a word for what it is
/// (`MessageView::in_a_line`).
String inALine(Json msg) => msg['line'] as String? ?? msg['body'] as String? ?? '';

class ReplyBar extends StatelessWidget {
  const ReplyBar({super.key, required this.store, required this.to, required this.onCancel, this.viewOnce = false});
  final GuildStore store;

  /// The message we answer.
  final Json to;
  final VoidCallback onCancel;

  /// View-once media goes without the reply (core's attach_menu).
  final bool viewOnce;

  @override
  Widget build(BuildContext context) {
    final style = TextStyle(color: Palette.muted);
    return Container(
      color: Palette.on(context).sidebar,
      padding: const EdgeInsets.fromLTRB(16, 6, 4, 6),
      child: Row(children: [
        Expanded(
          child: viewOnce
              ? EmojiText(Pure.noReply('view_once', replyName(to)), key: const ValueKey('no-reply'), store: store, style: style)
              : BoldLine(Pure.replying(replyName(to), inALine(to)),
                  store: store, after: afterName(to['tag'], app: false), maxLines: 1, overflow: TextOverflow.ellipsis, style: style),
        ),
        IconButton(tooltip: Pure.spoken('cancel_reply'), icon: const Icon(Icons.close, size: 18), onPressed: onCancel),
      ]),
    );
  }
}
