// Sharing into the app from another one (the share sheet: Android's
// ShareActivity.kt, iOS's Share extension and ShareIn.swift; see DESIGN.md,
// Sharing in from other apps): pick a chat, and it opens with the text in
// the box and its files waiting to send, all at once (they followed one by
// one), as Signal does. Which chats, in what order, and whom the search finds come
// from core (share_targets, Pure.shareMatching); this draws them.

import 'dart:io';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'attachments.dart';
import 'dms.dart' show PersonAvatar;
import 'pure.dart';
import 'staging.dart' show WaitingTile;
import 'store.dart';
import 'theme.dart';
import 'waiting_view.dart';

/// What a chat's composer takes up when it opens: set by the share picker.
class ShareDraft {
  ShareDraft({required this.group, required this.text, required this.files});
  final String group;
  final String text;
  final List<PickedFile> files;
}

/// Ask where [s] goes, then open that chat with it in the composer.
Future<void> showSharePicker(BuildContext context, GuildStore store, SharedIn s) async {
  // Core's words, for a pick's too (Pure.filesUnread).
  final unread = Pure.filesUnread(s.failed);
  if (unread != null) store.showNotice(unread);
  if (s.text.isEmpty && s.files.isEmpty) return;
  final t = await Navigator.of(context).push<Json>(MaterialPageRoute(builder: (_) => _SharePicker(store: store, share: s)));
  if (t == null) {
    // Closed without a chat: the share is gone (iOS's inbox was emptied
    // when it was taken), so are the copies made for it.
    for (final f in s.files) {
      try {
        await File(f.path).delete();
      } on FileSystemException {
        // Already gone.
      }
    }
    return;
  }
  final group = t['group'] as String;
  store.shareDraft = ShareDraft(group: group, text: s.text, files: s.files);
  // Null: one of Signal's own chats.
  await store.openGroup(group, server: t['server'] as String?);
}

class _SharePicker extends StatefulWidget {
  const _SharePicker({required this.store, required this.share});
  final GuildStore store;
  final SharedIn share;
  @override
  State<_SharePicker> createState() => _SharePickerState();
}

class _SharePickerState extends State<_SharePicker> {
  final search = TextEditingController();

  /// The chats from core (share_targets): Signal's own first, then each
  /// server's that take a plain message.
  List<Json>? targets;

  @override
  void initState() {
    super.initState();
    search.addListener(() => setState(() {}));
    _load();
  }

  @override
  void dispose() {
    search.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    List<Json> out = const [];
    try {
      out = ((await widget.store.guild.call('share_targets')) as List).cast<Json>();
    } catch (_) {}
    if (mounted) setState(() => targets = out);
  }

  @override
  Widget build(BuildContext context) {
    final s = widget.share;
    final shown = Pure.shareMatching(targets ?? const <Json>[], search.text);
    final what = [
      if (s.files.isNotEmpty) s.files.length == 1 ? s.files.first.name : Pure.chatLine('files', {'n': s.files.length}),
      if (s.text.isNotEmpty) s.text,
    ];
    return Scaffold(
      appBar: AppBar(title: Text(Pure.chat('find', 'share_to'))),
      body: Column(children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 4, 16, 4),
          child: Text(Pure.facts(what), maxLines: 2, overflow: TextOverflow.ellipsis, style: TextStyle(color: Palette.muted)),
        ),
        // Look before choosing who gets it: a tap opens one full size. They
        // can be taken away once they wait in the chat's composer.
        if (s.files.any(viewableWaiting))
          SizedBox(
            height: 72,
            child: ListView.separated(
              key: const ValueKey('share-files'),
              scrollDirection: Axis.horizontal,
              padding: const EdgeInsets.fromLTRB(16, 4, 16, 4),
              itemCount: s.files.length,
              separatorBuilder: (_, __) => const SizedBox(width: 8),
              itemBuilder: (_, i) => WaitingTile(file: s.files[i], onOpen: () => viewWaiting(context, s.files, s.files[i])),
            ),
          ),
        Padding(
          padding: const EdgeInsets.fromLTRB(12, 4, 12, 8),
          child: TextField(
            controller: search,
            decoration: InputDecoration(prefixIcon: const Icon(Icons.search_rounded), hintText: Pure.chat('find', 'search_chats'), isDense: true),
          ),
        ),
        Expanded(
          child: targets == null
              ? const Center(child: CircularProgressIndicator())
              : shown.isEmpty
                  ? Center(child: Text(Pure.chat('find', 'no_chats'), style: TextStyle(color: Palette.muted)))
                  : ListView.builder(
                      itemCount: shown.length,
                      itemBuilder: (_, i) {
                        final t = shown[i];
                        return ShareTargetTile(store: widget.store, target: t, onTap: () => Navigator.of(context).pop(t));
                      },
                    ),
        ),
      ]),
    );
  }
}

/// One of core's share_targets, in a list to pick from: here and in
/// Forward's (forward.dart).
class ShareTargetTile extends StatelessWidget {
  const ShareTargetTile({super.key, required this.store, required this.target, required this.onTap, this.trailing});
  final GuildStore store;
  final Json target;
  final VoidCallback? onTap;
  final Widget? trailing;

  @override
  Widget build(BuildContext context) {
    final t = target;
    return ListTile(
      leading: t['peer'] is String && t['note_to_self'] != true
          ? PersonAvatar(store: store, name: t['name'] as String? ?? '', seed: t['peer'] as String, radius: 16)
          // As wide as a photo, so the names line up.
          : SizedBox(
              width: 32,
              child: Icon(
                  t['note_to_self'] == true
                      ? Icons.note_alt_outlined
                      : switch (t['kind']) {
                          'dm' => Icons.person_rounded,
                          'group' => Icons.group_rounded,
                          'announcement' => Icons.campaign_rounded,
                          _ => Icons.tag_rounded,
                        },
                  color: Palette.muted)),
      title: Text(t['name'] as String? ?? '', maxLines: 1, overflow: TextOverflow.ellipsis),
      // A server's channel says which server; Signal's own chats don't.
      subtitle: t['server'] == null ? null : Text(t['server_name'] as String? ?? '', maxLines: 1, overflow: TextOverflow.ellipsis),
      trailing: trailing,
      onTap: onTap,
    );
  }
}
