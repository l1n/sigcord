// The video of a link's card (docs/design/card-videos.md), where the card's
// still is: the still itself until the video is here, then the tile any
// video in the chat has (a tap plays it in the viewer), or a GIF, which
// loops in the card. Ours on its way, or that failed, says so over the
// still (sending.dart). The computer's twin is
// apps/desktop/src/app/card_video.rs.

import 'dart:typed_data';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'downloads.dart';
import 'files_again.dart';
import 'image_viewer.dart' show viewAttachment;
import 'player.dart';
import 'sending.dart';
import 'steady.dart';
import 'store.dart';
import 'theme.dart';

/// [messages], each followed by the one in its card.
Iterable<Json> withCardVideos(Iterable<Json> messages) sync* {
  for (final m in messages) {
    yield m;
    if (m['card_video'] case final Map v when v['sending'] == null) yield v.cast<String, dynamic>();
  }
}

/// As high as a video in the chat gets.
const _max = Size(double.infinity, 320);

class CardVideo extends StatefulWidget {
  const CardVideo({super.key, required this.store, required this.msg, required this.still, required this.title});
  final GuildStore store;

  /// The message it came as, its sender's second.
  final Json msg;

  /// The card's picture, if it has one.
  final Json? still;
  final String title;

  @override
  State<CardVideo> createState() => _CardVideoState();
}

class _CardVideoState extends State<CardVideo> {
  /// The video's own size, once it's read.
  late Size? _own = _had();
  Size? _had() => switch (widget.store.attachmentsOf(widget.msg).firstOrNull) { null => null, final a => Videos.here(a)?.$2?.size };

  void _read(Size? size) {
    if (size != null && !size.isEmpty && size != _own) setState(() => _own = size);
  }

  @override
  void didUpdateWidget(CardVideo old) {
    super.didUpdateWidget(old);
    // Another one. (Ours, sent, is the same under another id.)
    if (old.msg['sent_at'] != widget.msg['sent_at']) _own = _had();
  }

  @override
  Widget build(BuildContext context) {
    final CardVideo(:store, :msg, :still, :title) = widget;
    final a = store.attachmentsOf(msg).firstOrNull;
    if (a == null) return const SizedBox.shrink();
    final picture = _Still(store: store, image: still);
    Widget over(Widget? top) => ClipRRect(
          borderRadius: BorderRadius.circular(8),
          child: Stack(fit: StackFit.expand, children: [picture, if (top != null) top]),
        );
    Widget plain([Widget? middle]) => over(middle == null ? null : Center(child: middle));
    return SendingOver(
      msg: msg,
      actions: store.sendingActions(msg),
      child: PictureBox(
        size: _size(a),
        child: Comes(
          // The message's, not the file's: sent, ours gets another id.
          key: ValueKey((msg['author'], msg['sent_at'])),
          store: store,
          a: a,
          group: msg['group'] as String?,
          builder: (context, comes, ask) {
            // (Ours on its way: its file may not even be here yet.)
            if (msg['sending'] is Map) return plain();
            if (Downloads.of(store).gone(a) case final gone?) return over(GoneInCard(store: store, a: a, gone: gone));
            if (comes == null) return plain();
            if (!comes) return plain(DownloadPill(a: a, onTap: ask));
            // It couldn't be had: the viewer tries again, and says why not.
            final missing = plain(DownloadPill(a: a, onTap: () => viewAttachment(context, store, a, msg: msg)));
            final key = ValueKey(a['id']);
            return a['kind'] == 'gif'
                ? InlineGifVideo(key: key, store: store, a: a, msg: msg, still: picture, onRead: _read, fallback: missing)
                : InlineVideo(key: key, store: store, a: a, msg: msg, still: picture, onRead: _read, title: title, fallback: missing);
          },
        ),
      ),
    );
  }

  /// The still's: it's there first, and the card stays as it is when the
  /// video comes. The video's own if no still says one or the video turns
  /// out to have another shape, as it fills its box and would be squeezed.
  Size _size(Json a) {
    final own = _own;
    Size? said;
    for (final x in [widget.still, a]) {
      final w = (x?['width'] as num?)?.toDouble() ?? 0, h = (x?['height'] as num?)?.toDouble() ?? 0;
      if (w > 0 && h > 0) said ??= Size(w, h);
    }
    if (own != null && !own.isEmpty && (said == null || (said.aspectRatio / own.aspectRatio - 1).abs() > 0.02)) said = own;
    return PictureSizes.within(said ?? const Size(320, 180), _max);
  }
}

/// The card's picture, filling the box; nothing but its ground until it's
/// here.
class _Still extends StatelessWidget {
  const _Still({required this.store, required this.image});
  final GuildStore store;
  final Json? image;

  @override
  Widget build(BuildContext context) {
    final ground = ColoredBox(color: Palette.on(context).rail);
    final image = this.image;
    if (image == null) return ground;
    return Loaded<Uint8List>(
      key: ValueKey(image['id']),
      future: store.attachmentBytes(image),
      builder: (context, snap) => switch (snap.data) {
        null => ground,
        final b => Image.memory(b, fit: BoxFit.cover, gaplessPlayback: true, excludeFromSemantics: true, errorBuilder: (_, __, ___) => ground),
      },
    );
  }
}
