// A custom emoji's card, as Discord shows on a click: the picture bigger,
// its name, and where it's from. Small on purpose: not the image viewer,
// which is for photos (see DESIGN.md, Image viewer). The desktop's is in
// apps/desktop/src/app/viewer.rs. A sticker opens its pack instead
// (sticker_pack.dart).

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'copy_ids.dart' show CopyTiles;
import 'messages.dart' show PackImage;
import 'store.dart';
import 'theme.dart';

/// Where a custom emoji ([seg]: pack_id, sticker_id) is from: this server's
/// name when it's one of its emoji, else null.
String? emojiServer(GuildStore store, Json seg) {
  final ours = store.emoji.any((e) => e['pack_id'] == seg['pack_id'] && e['sticker_id'] == seg['sticker_id']);
  if (!ours) return null;
  return store.servers.where((s) => s['id'] == store.serverId).firstOrNull?['name'] as String? ?? 'this server';
}

/// A custom emoji in a message ([seg]: a "custom" segment).
Future<void> showEmojiInfo(BuildContext context, GuildStore store, Json seg) {
  final name = seg['name'] as String? ?? '';
  final server = emojiServer(store, seg);
  final animated = store.animatedEmoji.contains(name);
  return _sheet(
    context,
    key: 'emoji-info',
    picture: PackImage.segment(store, seg, 96),
    title: ':$name:',
    lines: [
      server == null ? 'A custom emoji from another server' : 'A custom emoji from $server',
      if (animated) 'Animated',
    ],
    // Developer Mode's ids (copy_ids.dart).
    footer: CopyTiles(
        store: store,
        target: {'kind': 'emoji', 'name': name, 'pack_id': seg['pack_id'], 'sticker_id': seg['sticker_id']}),
  );
}

Future<void> _sheet(BuildContext context,
        {required String key, required Widget picture, required String title, List<String> lines = const [], Widget? footer}) =>
    showModalBottomSheet<void>(
      context: context,
      builder: (ctx) => SafeArea(
        child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          Padding(
            key: ValueKey(key),
            padding: const EdgeInsets.fromLTRB(20, 20, 20, 16),
            child: Row(crossAxisAlignment: CrossAxisAlignment.center, children: [
              picture,
              const SizedBox(width: 16),
              Expanded(
                child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
                  Text(title, style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
                  for (final l in lines) ...[const SizedBox(height: 4), Text(l, style: TextStyle(color: Palette.muted))],
                ]),
              ),
            ]),
          ),
          if (footer != null) footer,
        ]),
      ),
    );
