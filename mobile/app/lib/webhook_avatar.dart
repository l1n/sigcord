// Webhook and bridged authors (a Discord member's post carried over by a
// bridge, a CI bot's through a webhook): the picture their host sent for
// them (core's `webhook_avatar`, an attachment), else their initial; their
// name with its tag (name_tag.dart); and their card, which Discord shows for an app's
// post instead of a member's profile. See DESIGN.md, Bridges.

import 'dart:typed_data';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'dms.dart' show PersonAvatar;
import 'emoji.dart' show EmojiText;
import 'image_viewer.dart' show openViewer, attachmentItem;
import 'name_tag.dart';
import 'pure.dart';
import 'steady.dart';
import 'store.dart';
import 'theme.dart';

/// Who a message is from as it shows: a webhook or bridged author's name
/// ("Replying to Dee"), not their host's.
String replyName(Json msg) => msg['webhook'] as String? ?? msg['author_name'] as String? ?? '';

/// What a webhook or bridged author's card says about where the post came
/// from, and whose app carried it.
String webhookOrigin(Json msg) => Pure.webhookOrigin(msg['author_name'] as String? ?? '', msg['bridged_from'] as String?);

/// A webhook or bridged author's name and its tag, in a row (search, the
/// inbox).
class WebhookName extends StatelessWidget {
  const WebhookName({super.key, required this.store, required this.name, required this.tag, this.style});
  final GuildStore? store;
  final String name;

  /// The message's `tag`.
  final Object? tag;
  final TextStyle? style;

  @override
  Widget build(BuildContext context) {
    final st = style ?? TextStyle(fontWeight: FontWeight.w700, color: Palette.header);
    return Row(mainAxisSize: MainAxisSize.min, children: [
      Flexible(
        child: store != null
            ? EmojiText(name, store: store!, maxLines: 1, overflow: TextOverflow.ellipsis, style: st)
            : Text(name, maxLines: 1, overflow: TextOverflow.ellipsis, style: st),
      ),
      ...afterName(tag),
    ]);
  }
}

/// A tap on a webhook post's picture or name: its card. `onViewHost` opens
/// the host's own profile (after the card closes).
Future<void> showWebhookCard(BuildContext context, GuildStore store, Json msg, {required void Function(String aci) onViewHost}) =>
    showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      builder: (ctx) => WebhookCard(
        store: store,
        msg: msg,
        onViewHost: () {
          Navigator.pop(ctx);
          onViewHost(msg['author'] as String);
        },
      ),
    );

/// The card itself: picture, name and its tag; where it came from; the host a
/// tap away (theirs isn't this author's profile).
class WebhookCard extends StatelessWidget {
  const WebhookCard({super.key, required this.store, required this.msg, required this.onViewHost});
  final GuildStore store;
  final Json msg;
  final VoidCallback onViewHost;

  @override
  Widget build(BuildContext context) {
    final name = replyName(msg);
    final host = msg['author_name'] as String? ?? '';
    return SafeArea(
      child: SingleChildScrollView(
        key: const ValueKey('webhook-card'),
        padding: const EdgeInsets.fromLTRB(16, 20, 16, 12),
        child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
          Row(children: [
            Semantics(button: msg['webhook_avatar'] is Map, label: msg['webhook_avatar'] is Map ? Pure.spoken('show_picture') : null, child: GestureDetector(
              key: const ValueKey('webhook-card-photo'),
              onTap: msg['webhook_avatar'] is Map
                  ? () => openViewer(context, store, [attachmentItem(store, (msg['webhook_avatar'] as Map).cast<String, dynamic>(), name: name)])
                  : null,
              child: WebhookAvatar(store: store, name: name, picture: msg['webhook_avatar'] as Json?, radius: 34),
            )),
            const SizedBox(width: 14),
            Expanded(
              child: WebhookName(
                  store: store, name: name, tag: msg['tag'], style: TextStyle(fontSize: 20, fontWeight: FontWeight.w800, color: Palette.header)),
            ),
          ]),
          const SizedBox(height: 14),
          const Divider(height: 1),
          const SizedBox(height: 12),
          EmojiText(webhookOrigin(msg), store: store, ours: true, style: TextStyle(color: Palette.muted)),
          const SizedBox(height: 4),
          TextButton(
            key: const ValueKey('webhook-card-host'),
            onPressed: onViewHost,
            style: TextButton.styleFrom(padding: EdgeInsets.zero, visualDensity: VisualDensity.compact),
            child: EmojiText(Pure.serverLine('view_host', {'name': host}), store: store, ours: true, style: TextStyle(color: Palette.link)),
          ),
        ]),
      ),
    );
  }
}

/// A webhook's or bridged author's picture, round; their initial while it
/// loads, or when there's none or it can't be drawn.
class WebhookAvatar extends StatelessWidget {
  const WebhookAvatar({super.key, required this.store, required this.name, this.picture, this.radius = 20});
  final GuildStore store;

  /// The name it was posted as.
  final String name;

  /// The attachment its host sent ({id, content_type, …}), if any.
  final Json? picture;
  final double radius;

  @override
  Widget build(BuildContext context) {
    final initial = PersonAvatar(store: store, name: name, seed: 'webhook:$name', radius: radius);
    final pic = picture;
    if (pic == null) return initial;
    final side = radius * 2;
    final px = (side * MediaQuery.devicePixelRatioOf(context)).round();
    return Loaded<Uint8List>(
      key: ValueKey(pic['id']),
      // The store keeps the future, so a rebuild doesn't fetch again.
      future: store.attachmentBytes(pic),
      builder: (context, snap) {
        final b = snap.data;
        if (b == null) return initial;
        // Round at its size even in a wider slot (the message row's), where
        // CircleAvatar paints its circle in the middle too.
        return Center(
          widthFactor: 1,
          heightFactor: 1,
          child: ClipOval(
            child: Container(
              key: const ValueKey('webhook-picture'),
              width: side,
              height: side,
              color: Palette.rail,
              child: Image.memory(b,
                  width: side,
                  height: side,
                  fit: BoxFit.cover,
                  cacheWidth: px,
                  gaplessPlayback: true,
                  errorBuilder: (context, error, stack) => initial),
            ),
          ),
        );
      },
    );
  }
}
