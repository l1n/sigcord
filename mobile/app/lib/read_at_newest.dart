// Settings' "Mark as read only at the newest message" (DESIGN.md,
// Navigation: When a chat is read). Core keeps it, on this device only, and
// has the rule; the chat's list says when its newest message is in view
// (jump.dart), GuildStore.reachedNewest tells core.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'pure.dart';
import 'store.dart';

class ReadAtNewestTile extends StatelessWidget {
  const ReadAtNewestTile({super.key, required this.store});
  final GuildStore store;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
        listenable: store,
        builder: (context, _) => SwitchListTile(
          key: const ValueKey('read-at-newest'),
          secondary: const Icon(Icons.mark_chat_read_outlined),
          title: Text(Pure.chatWords['read_at_newest'] as String),
          subtitle: Text(Pure.chatWords['read_at_newest_note'] as String),
          value: store.readAtNewest,
          onChanged: store.setReadAtNewest,
        ),
      );
}
