// Mark Unread on the phone (DESIGN.md, Navigation: Mark Unread): in a
// message's long-press sheet, and in a chat's or channel's menu where Mark
// as read isn't. Core says where each is offered (a message's and a chat's
// `can_mark_unread`), moves the read position and keeps the chat unread
// while it's open; the store takes the open chat's NEW line again.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'pure.dart';
import 'store.dart';

/// Mark unread, in a message's sheet: it and what follows are unread again.
Widget markUnreadMessageTile(BuildContext sheet, GuildStore store, Json msg) => ListTile(
      key: const ValueKey('message-mark-unread'),
      leading: const Icon(Icons.mark_chat_unread_outlined),
      title: Text(Pure.appWords['mark_unread'] as String),
      onTap: () {
        Navigator.pop(sheet);
        store.run(() => store.markUnread(msg));
      },
    );

/// Mark unread, in a chat's or channel's menu: shown where the chat's
/// `can_mark_unread` says (nothing to read, so Mark as read isn't there).
Widget markUnreadChatTile(BuildContext sheet, GuildStore store, Json ch) => ListTile(
      key: const ValueKey('chat-mark-unread'),
      leading: const Icon(Icons.mark_chat_unread_outlined),
      title: Text(Pure.appWords['mark_unread'] as String),
      onTap: () {
        Navigator.pop(sheet);
        store.run(() => store.markChatUnread(ch['group'] as String));
      },
    );
