// A file that Signal has deleted (docs/design/files-again.md): what stands
// where it would be while others are asked for it, or once nobody has it.
// The words, and whether there's a button, are core's (`file_again`), the
// desktop's too; downloads.dart asks for them.

import 'dart:math' as math;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'attachments.dart';
import 'downloads.dart';
import 'store.dart';
import 'theme.dart';

/// Under this a box has no room for its words above the button.
const _tall = 110.0;

/// [a] in a message: in the [box] the picture will have, so nothing moves
/// when it comes; beside its name for a voice message or a plain file
/// (null).
class GoneFile extends StatelessWidget {
  const GoneFile({super.key, required this.store, required this.a, required this.gone, this.box});
  final GuildStore store;
  final Json a;

  /// guild_core::files_again::AgainView.
  final Json gone;
  final Size? box;

  @override
  Widget build(BuildContext context) {
    final tall = (box?.height ?? 0) >= _tall;
    final said = Text(gone['text'] as String, style: TextStyle(fontSize: tall ? 12.5 : 12, color: Palette.muted));
    final ask = _AskButton(store: store, a: a, gone: gone);
    final icon = switch (a['kind']) {
      'voice' => Icons.mic_none_rounded,
      'picture' => gone['asking'] == true ? Icons.image_outlined : Icons.hide_image_outlined,
      _ => fileIcon(attachmentMime(a)),
    };
    return Padding(
      padding: const EdgeInsets.only(top: 6),
      child: Container(
        key: ValueKey('gone-${a['id']}'),
        width: box == null ? null : math.max(box!.width, tall ? 180 : 300),
        constraints: box == null ? const BoxConstraints(maxWidth: 340) : BoxConstraints(minHeight: box!.height),
        padding: EdgeInsets.symmetric(horizontal: 12, vertical: box == null ? 10 : 6),
        decoration: BoxDecoration(
          color: Palette.on(context).sidebar,
          borderRadius: BorderRadius.circular(8),
          border: Border.all(color: Palette.on(context).rail),
        ),
        child: tall
            ? Column(mainAxisSize: MainAxisSize.min, mainAxisAlignment: MainAxisAlignment.center, children: [
                if (box!.height > 150) ...[Icon(icon, size: 34, color: Palette.muted), const SizedBox(height: 10)],
                DefaultTextStyle.merge(textAlign: TextAlign.center, child: said),
                if (gone['button'] != null) ...[const SizedBox(height: 10), ask],
              ])
            : Row(mainAxisSize: MainAxisSize.min, children: [
                // A strip of a picture has no more room than its words and
                // button take.
                if (box == null) ...[Icon(icon, size: 28, color: Palette.muted), const SizedBox(width: 10)],
                Flexible(
                  child: box != null
                      ? said
                      : Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
                          Text(attachmentName(a), maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(color: Palette.header, fontWeight: FontWeight.w600)),
                          said,
                        ]),
                ),
                if (gone['button'] != null) ...[const SizedBox(width: 10), ask],
              ]),
      ),
    );
  }
}

/// Nothing while it's being asked for: there's no more to press.
class _AskButton extends StatelessWidget {
  const _AskButton({required this.store, required this.a, required this.gone});
  final GuildStore store;
  final Json a;
  final Json gone;

  @override
  Widget build(BuildContext context) {
    final label = gone['button'] as String?;
    if (label == null) return const SizedBox.shrink();
    return Material(
      color: Palette.chat,
      shape: StadiumBorder(side: BorderSide(color: Palette.rail)),
      clipBehavior: Clip.antiAlias,
      child: Semantics(button: true, child: InkWell(
        key: ValueKey('ask-${a['id']}'),
        onTap: () => Downloads.of(store).askAgain(a),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 9),
          child: Text(label, style: TextStyle(fontSize: 13, fontWeight: FontWeight.w600, color: Palette.header)),
        ),
      )),
    );
  }
}

/// A card's video (card_video.dart): over the card's still, which stays,
/// darkened.
class GoneInCard extends StatelessWidget {
  const GoneInCard({super.key, required this.store, required this.a, required this.gone});
  final GuildStore store;
  final Json a;

  /// guild_core::files_again::AgainView.
  final Json gone;

  @override
  Widget build(BuildContext context) => ColoredBox(
        key: ValueKey('card-gone-${a['id']}'),
        color: const Color(0xB0000000),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 12),
          child: Column(mainAxisAlignment: MainAxisAlignment.center, children: [
            Text(gone['text'] as String, textAlign: TextAlign.center, style: const TextStyle(color: Colors.white, fontSize: 12.5)),
            if (gone['button'] != null) ...[const SizedBox(height: 10), _AskButton(store: store, a: a, gone: gone)],
          ]),
        ),
      );
}

/// [a] in the viewer: [child], or over the dark what's said of a file that
/// Signal has deleted. [back]: it's here at last, before it's drawn.
class GoneInViewer extends StatefulWidget {
  const GoneInViewer({super.key, required this.store, required this.a, required this.back, required this.child});
  final GuildStore store;
  final Json a;
  final VoidCallback back;
  final WidgetBuilder child;
  @override
  State<GoneInViewer> createState() => _GoneInViewerState();
}

class _GoneInViewerState extends State<GoneInViewer> {
  late final _downloads = Downloads.of(widget.store);
  late Json? _gone = _downloads.gone(widget.a);

  @override
  void initState() {
    super.initState();
    _downloads.addListener(_look);
  }

  @override
  void dispose() {
    _downloads.removeListener(_look);
    super.dispose();
  }

  void _look() {
    final now = _downloads.gone(widget.a);
    if (identical(now, _gone)) return;
    if (now == null) widget.back();
    setState(() => _gone = now);
  }

  @override
  Widget build(BuildContext context) {
    final gone = _gone;
    if (gone == null) return widget.child(context);
    return Center(
      child: Padding(
        key: const ValueKey('viewer-gone'),
        padding: const EdgeInsets.symmetric(horizontal: 32),
        child: Column(mainAxisSize: MainAxisSize.min, children: [
          Icon(gone['asking'] == true ? Icons.image_outlined : Icons.hide_image_outlined, size: 56, color: Colors.white54),
          const SizedBox(height: 12),
          Text(gone['text'] as String, textAlign: TextAlign.center, style: const TextStyle(color: Colors.white, fontSize: 14)),
          if (gone['button'] != null) ...[const SizedBox(height: 12), _AskButton(store: widget.store, a: widget.a, gone: gone)],
        ]),
      ),
    );
  }
}
