// Pictures that don't blink or move the chat (see DESIGN.md, Navigation,
// Keeping your place). What has loaded before is drawn in the first frame a
// widget has, and a picture stands in its own box from then on: while its
// bytes load, while they're decoded, and drawn.

import 'dart:math' as math;
import 'dart:typed_data';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'theme.dart';

/// A [FutureBuilder] whose first frame has what's already here. A plain
/// one's is always empty, even for a load done long ago, so whatever was
/// built again (a row scrolled back to, a list in another order) blinked.
class Loaded<T extends Object> extends StatelessWidget {
  const Loaded({super.key, required this.future, required this.builder});

  /// The same one for the same thing, as the store's caches give.
  final Future<T?>? future;
  final AsyncWidgetBuilder<T?> builder;

  /// What the loads that are done gave, for as long as they're kept.
  static final _gave = Expando<Object>();

  @override
  Widget build(BuildContext context) {
    final load = future;
    return FutureBuilder<T?>(
      future: load,
      initialData: load == null ? null : _gave[load] as T?,
      builder: (context, snap) {
        // Only once it's done: until then a changed load has the last one's.
        if (load != null && snap.connectionState == ConnectionState.done) _gave[load] = snap.data;
        return builder(context, snap);
      },
    );
  }
}

/// How big pictures are in the chat: as they were drawn before, else as
/// their sender said.
class PictureSizes {
  static const _keep = 500;
  static final _drawn = <String, Size>{};

  /// For tests.
  static void forget() => _drawn.clear();

  /// Picture [id]'s size within [max]; null if nobody knows yet.
  static Size? of(String id, Size? said, Size max) {
    final s = _drawn[id] ?? said;
    return s == null ? null : within(s, max);
  }

  /// [s] made to fit in [max], never larger than it is.
  static Size within(Size s, Size max) =>
      s.isEmpty ? Size.zero : s * math.min(1.0, math.min(max.width / s.width, max.height / s.height));

  /// It turned out to be [size]: its size within [max] from now on, and
  /// remembered. What was known before stands if it's the same to a pixel:
  /// a picture decoded smaller is rounded.
  static Size drew(String id, Size size, Size? said, Size max) {
    final was = of(id, said, max), box = within(size, max);
    if (was != null && (was.width - box.width).abs() <= 1 && (was.height - box.height).abs() <= 1) return was;
    _note(id, size);
    return box;
  }

  /// It couldn't be had: [Size.zero], until it is. A failed load is asked
  /// for again at each draw, and must not make room for it each time.
  static void none(String id) => _note(id, Size.zero);

  static void _note(String id, Size size) {
    if (_drawn[id] == size) return;
    _drawn.remove(id);
    if (_drawn.length >= _keep) _drawn.remove(_drawn.keys.first);
    _drawn[id] = size;
  }
}

/// A picture's box: [size], or as much of it as there's room for, in the
/// same shape.
class PictureBox extends StatelessWidget {
  const PictureBox({super.key, required this.size, this.child});
  final Size size;
  final Widget? child;

  @override
  Widget build(BuildContext context) => size.isEmpty
      ? const SizedBox.shrink()
      : ConstrainedBox(
          constraints: BoxConstraints(maxWidth: size.width, maxHeight: size.height),
          child: AspectRatio(aspectRatio: size.width / size.height, child: child),
        );
}

/// A picture whose bytes are here, in its box ([PictureSizes]) from the
/// first frame. One nobody has measured waits in one of size [unknown], and
/// takes its own when it's drawn: once, as it's remembered.
class SteadyImage extends StatelessWidget {
  const SteadyImage(this.bytes,
      {super.key, required this.id, required this.max, required this.error, this.said, this.unknown = Size.zero, this.cacheWidth});
  final Uint8List bytes;

  /// The file's, for its size.
  final String id;

  /// The size its sender said it is.
  final Size? said;
  final Size max;
  final Size unknown;
  final int? cacheWidth;

  /// Instead of one that can't be drawn.
  final WidgetBuilder error;

  @override
  Widget build(BuildContext context) => Image.memory(
        bytes,
        cacheWidth: cacheWidth,
        // Its box is its shape, to a pixel.
        fit: BoxFit.cover,
        gaplessPlayback: true,
        // Whoever draws it says what it is.
        excludeFromSemantics: true,
        errorBuilder: (context, _, __) => error(context),
        frameBuilder: (context, child, _, __) {
          final image = child is RawImage ? child.image : null;
          if (image == null) {
            final known = PictureSizes.of(id, said, max) ?? Size.zero;
            return PictureBox(size: known.isEmpty ? unknown : known, child: ColoredBox(color: Palette.sidebar));
          }
          return PictureBox(size: PictureSizes.drew(id, Size(image.width.toDouble(), image.height.toDouble()), said, max), child: child);
        },
      );
}
