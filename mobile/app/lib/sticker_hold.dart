// Hold a sticker to see it big, as Signal's and Telegram's pickers do (see
// DESIGN.md, Stickers): a hold on a cell shows that sticker large over the
// grid, playing if it moves; sliding the finger shows each sticker it
// passes; letting go closes it and sends nothing.
//
// One long-press recognizer sits over the whole grid, not one per cell, so
// the finger can move from cell to cell; the cell under it is found by a
// hit test (each cell is a [HoldCell]). It only wins once the finger has
// stayed still for a long press, so a quick drag still scrolls (the grid's
// drag takes the arena first) and a quick tap still sends (the cell's).
// On the desktop the picker's preview area shows it on hover instead
// (apps/desktop/src/app/stickers.rs).

import 'dart:math' as math;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/gestures.dart' show HitTestResult;
import 'package:flutter/rendering.dart' show RenderMetaData;
import 'package:flutter/services.dart' show HapticFeedback;

import 'emoji.dart' show EmojiGlyph;
import 'messages.dart' show PackImage;
import 'store.dart';
import 'theme.dart';

/// What a [HoldCell] carries for the hit test.
class _Held {
  const _Held(this.sticker);
  final Json sticker;
}

/// A cell a hold can show: [sticker] as the picker has it
/// ({pack_id, pack_key, sticker_id, fallback}).
class HoldCell extends StatelessWidget {
  const HoldCell({super.key, required this.sticker, required this.child});
  final Json sticker;
  final Widget child;

  @override
  Widget build(BuildContext context) => MetaData(metaData: _Held(sticker), behavior: HitTestBehavior.opaque, child: child);
}

/// Over a grid of [HoldCell]s: a hold shows the one under the finger big.
class StickerHold extends StatefulWidget {
  const StickerHold({super.key, required this.store, required this.child, this.caption});
  final GuildStore store;
  final Widget child;

  /// A line under the big sticker (its pack's title), if there is one.
  final String? Function(Json sticker)? caption;

  @override
  State<StickerHold> createState() => _StickerHoldState();
}

class _StickerHoldState extends State<StickerHold> {
  Json? held;

  /// The cell under [global], if any; between cells the last one stays.
  void _at(Offset global) {
    final hits = HitTestResult();
    WidgetsBinding.instance.hitTestInView(hits, global, View.of(context).viewId);
    for (final e in hits.path) {
      final t = e.target;
      if (t is RenderMetaData && t.metaData is _Held) {
        final s = (t.metaData as _Held).sticker;
        if (held == null || held!['pack_id'] != s['pack_id'] || held!['sticker_id'] != s['sticker_id']) {
          if (held != null) HapticFeedback.selectionClick();
          setState(() => held = s);
        }
        return;
      }
    }
  }

  void _close() {
    if (held != null) setState(() => held = null);
  }

  @override
  Widget build(BuildContext context) {
    final h = held;
    // The grid sizes the stack (a pack's few stickers make a short sheet);
    // the big one covers it.
    return Stack(children: [
      GestureDetector(
        // Only a bigger look at what's under the finger.
        excludeFromSemantics: true,
        onLongPressStart: (d) {
          HapticFeedback.mediumImpact();
          _at(d.globalPosition);
        },
        onLongPressMoveUpdate: (d) => _at(d.globalPosition),
        onLongPressEnd: (_) => _close(),
        onLongPressCancel: _close,
        child: widget.child,
      ),
      if (h != null)
        Positioned.fill(
          // The finger stays on the grid underneath: the hit test above
          // looks through this.
          child: IgnorePointer(child: StickerLightbox(store: widget.store, sticker: h, caption: widget.caption?.call(h))),
        ),
    ]);
  }
}

/// A held sticker, big over what's behind it.
class StickerLightbox extends StatelessWidget {
  const StickerLightbox({super.key, required this.store, required this.sticker, this.caption});
  final GuildStore store;
  final Json sticker;
  final String? caption;

  @override
  Widget build(BuildContext context) {
    final emoji = sticker['fallback'] as String? ?? '';
    return Container(
      key: const ValueKey('sticker-lightbox'),
      color: Palette.sidebar.withValues(alpha: 0.9),
      alignment: Alignment.center,
      child: LayoutBuilder(builder: (context, c) {
        // As big as the space allows with room for its lines, up to 256.
        final side = math.max(96.0, math.min(256.0, math.min(c.maxWidth - 32, c.maxHeight - 76)));
        return Column(mainAxisSize: MainAxisSize.min, children: [
          PackImage(
            key: ValueKey('lightbox ${sticker['pack_id']} ${sticker['sticker_id']}'),
            store: store,
            packId: sticker['pack_id'] as String,
            packKey: sticker['pack_key'] as String,
            stickerId: sticker['sticker_id'] as int,
            size: side,
            fallback: emoji,
          ),
          const SizedBox(height: 10),
          if (emoji.isNotEmpty) EmojiGlyph(emoji, store: store, size: 26),
          if (caption != null && caption!.isNotEmpty)
            Text(caption!, maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(color: Palette.muted, fontWeight: FontWeight.w600)),
        ]);
      }),
    );
  }
}
