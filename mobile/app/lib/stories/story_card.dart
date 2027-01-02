// A text story's card, as Signal draws it: 720×1280 (9:16) scaled to fit,
// a colour or a gradient behind, the text at guild-core's size for its
// length (its `text` layout), centred unless long, with an optional
// rounded highlight behind it, and a link as a card under it. Signal's own
// fonts (Inter, EB Garamond, Parisienne, Barlow Condensed) aren't shipped:
// each style maps to a font the platform has. Also the small previews the
// list shows of a story.

import 'dart:math' as math;

import 'package:flutter/foundation.dart';
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import '../downloads.dart' show Comes;
import '../emoji.dart' show EmojiText;
import '../player.dart' show Videos;
import '../pure.dart';
import '../steady.dart';
import '../store.dart';
import 'stories_model.dart';

/// Signal's card, in its own pixels.
const cardW = 720.0, cardH = 1280.0;

/// The largest 9:16 box inside [max] (a width alone when the height is
/// unbounded, as in a list).
Size fitCard(Size max) {
  final w = max.width.isFinite ? max.width : cardW;
  final h = max.height.isFinite ? max.height : w * cardH / cardW;
  final k = math.min(w / cardW, h / cardH);
  return Size(cardW * k, cardH * k);
}

/// Where a gradient starts and ends for Signal's angle: 0 bottom to top,
/// 90 left to right, 180 top to bottom.
(Alignment, Alignment) gradientEnds(num angle) {
  final r = angle * math.pi / 180;
  final s = math.sin(r), c = math.cos(r);
  Alignment at(double x, double y) => Alignment(x.abs() < 1e-9 ? 0 : x, y.abs() < 1e-9 ? 0 : y);
  return (at(-s, c), at(s, -c));
}

Color argb(Object? v, [int fallback = 0xFFFBFBFB]) => Color(((v as num?)?.toInt() ?? fallback) & 0xFFFFFFFF);

/// The card's background (a Background from core, as JSON).
BoxDecoration storyBackground(Json? bg) {
  if (bg?['kind'] == 'gradient') {
    final colors = [for (final c in (bg!['colors'] as List? ?? const [])) argb(c)];
    if (colors.length >= 2) {
      final pos = [for (final p in (bg['positions'] as List? ?? const [])) (p as num).toDouble()];
      final (begin, end) = gradientEnds((bg['angle'] as num?) ?? 0);
      return BoxDecoration(gradient: LinearGradient(begin: begin, end: end, colors: colors, stops: pos.length == colors.length ? pos : null));
    }
    if (colors.length == 1) return BoxDecoration(color: colors.first);
  }
  return BoxDecoration(color: argb(bg?['color'], 0xFF6888B8));
}

/// A style's font on this platform: no font files of our own.
({String? family, List<String>? fallback}) storyFont(String? family) {
  final ios = defaultTargetPlatform == TargetPlatform.iOS || defaultTargetPlatform == TargetPlatform.macOS;
  // Not translated: fonts' names.
  return switch (family) {
    'serif' => ios ? (family: 'Georgia', fallback: const ['Times New Roman']) : (family: 'serif', fallback: null),
    'script' => ios ? (family: 'Snell Roundhand', fallback: const ['Savoye LET']) : (family: 'cursive', fallback: null),
    'condensed' => ios ? (family: 'Avenir Next Condensed', fallback: null) : (family: 'sans-serif-condensed', fallback: null),
    _ => (family: null, fallback: null),
  };
}

/// The text's style at [k] screen pixels per card pixel.
TextStyle storyTextStyle(Json layout, double k) {
  final f = storyFont(layout['family'] as String?);
  return TextStyle(
    fontSize: ((layout['font_px'] as num?)?.toDouble() ?? 59) * k,
    height: 1.25,
    color: argb(layout['color']),
    fontWeight: layout['bold'] == true ? FontWeight.w800 : FontWeight.w400,
    fontFamily: f.family,
    fontFamilyFallback: f.fallback,
  );
}

/// A text story's card, fitted to the space it's given.
class StoryCard extends StatelessWidget {
  const StoryCard({super.key, required this.background, required this.layout, this.text = '', this.preview, this.editor, this.round = true, this.store});

  /// Core's Background JSON.
  final Json? background;

  /// Core's TextLayout JSON: {font_px, left, color, fill, family, bold}.
  final Json layout;
  final String text;

  /// A link preview: {url, title, description}.
  final Json? preview;

  /// In place of the text (the composer's field), drawn in the same box.
  final Widget Function(TextStyle style, TextAlign align)? editor;
  final bool round;

  /// Draws the text's emoji as Twemoji, as the app's other text (the
  /// platform may have no emoji font); none: plain text.
  final GuildStore? store;

  /// A story's card, from a StoryView core gives.
  static StoryCard of(Json story, {Key? key, bool round = true, GuildStore? store}) {
    final body = (story['body'] as Map?)?.cast<String, dynamic>() ?? const {};
    return StoryCard(
      key: key,
      background: (body['background'] as Map?)?.cast<String, dynamic>(),
      layout: (story['text'] as Map?)?.cast<String, dynamic>() ?? Pure.storyTextLayout(body),
      text: body['text'] as String? ?? '',
      preview: (body['preview'] as Map?)?.cast<String, dynamic>(),
      round: round,
      store: store,
    );
  }

  @override
  Widget build(BuildContext context) => LayoutBuilder(builder: (context, c) {
        final size = fitCard(c.biggest);
        final k = size.height / cardH;
        final style = storyTextStyle(layout, k);
        final align = layout['left'] == true ? TextAlign.left : TextAlign.center;
        final fill = layout['fill'];
        final inner = (cardW - 2 * 64) * k;
        Widget words = editor?.call(style, align) ??
            (store == null
                ? Text(text, key: const ValueKey('story-card-text'), textAlign: align, style: style)
                : EmojiText(text, key: const ValueKey('story-card-text'), store: store!, textAlign: align, style: style));
        if (fill != null) {
          words = Container(
            key: const ValueKey('story-card-fill'),
            padding: EdgeInsets.all(28 * k),
            decoration: BoxDecoration(color: argb(fill), borderRadius: BorderRadius.circular(36 * k)),
            child: words,
          );
        }
        final link = preview;
        return SizedBox(
          width: size.width,
          height: size.height,
          child: ClipRRect(
            borderRadius: BorderRadius.circular(round ? 18 * k + 2 : 0),
            child: DecoratedBox(
              key: const ValueKey('story-card'),
              decoration: storyBackground(background),
              child: Center(
                child: Padding(
                  padding: EdgeInsets.symmetric(horizontal: 64 * k, vertical: 96 * k),
                  // Very long text shrinks rather than running off the card.
                  child: FittedBox(
                    fit: BoxFit.scaleDown,
                    child: SizedBox(
                      width: inner,
                      child: Column(
                        mainAxisSize: MainAxisSize.min,
                        crossAxisAlignment: layout['left'] == true ? CrossAxisAlignment.start : CrossAxisAlignment.center,
                        children: [
                          if (text.isNotEmpty || editor != null) words,
                          if (link != null) ...[SizedBox(height: 40 * k), _LinkCard(link: link, k: k, width: inner)],
                        ],
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
        );
      });
}

/// A text story's link, as a card under its text.
class _LinkCard extends StatelessWidget {
  const _LinkCard({required this.link, required this.k, required this.width});
  final Json link;
  final double k, width;

  @override
  Widget build(BuildContext context) {
    final url = link['url'] as String? ?? '';
    final title = link['title'] as String? ?? '';
    final desc = link['description'] as String? ?? '';
    final host = Uri.tryParse(url)?.host ?? url;
    return Container(
      key: const ValueKey('story-link'),
      width: width,
      padding: EdgeInsets.all(24 * k),
      decoration: BoxDecoration(color: Colors.white.withValues(alpha: 0.94), borderRadius: BorderRadius.circular(24 * k)),
      child: Row(children: [
        Container(
          width: 88 * k,
          height: 88 * k,
          decoration: BoxDecoration(color: const Color(0xFFE3E3E8), borderRadius: BorderRadius.circular(16 * k)),
          child: Icon(Icons.link_rounded, size: 48 * k, color: const Color(0xFF5E5E66)),
        ),
        SizedBox(width: 24 * k),
        Expanded(
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
            if (title.isNotEmpty)
              Text(title, maxLines: 2, overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 30 * k, fontWeight: FontWeight.w700, color: const Color(0xFF1B1B1D))),
            if (desc.isNotEmpty)
              Text(desc, maxLines: 2, overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 26 * k, color: const Color(0xFF3C3C43))),
            Text(host, maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 24 * k, color: const Color(0xFF6E6E76))),
          ]),
        ),
      ]),
    );
  }
}

/// A small picture of a story for the list: its card, photo or video's
/// first frame.
class StoryThumb extends StatelessWidget {
  const StoryThumb({super.key, required this.store, required this.story, this.width = 40});
  final GuildStore store;
  final Json story;
  final double width;

  /// [drawn], if it may be fetched unopened, else [icon].
  Widget _coming(Json file, Widget icon, Widget Function() drawn) =>
      Comes(key: ValueKey(file['id']), store: store, a: file, builder: (_, comes, __) => comes == true ? drawn() : icon);

  @override
  Widget build(BuildContext context) {
    final h = width * cardH / cardW;
    final file = storyFile(story);
    Widget icon(IconData i) => ColoredBox(color: const Color(0xFF2B2D31), child: Center(child: Icon(i, size: width * 0.5, color: Colors.white70)));
    final Widget inside;
    if (file == null) {
      inside = StoryCard.of(story, round: false, store: store);
    } else if (story['video'] == true) {
      inside = _coming(file, icon(Icons.play_arrow_rounded), () => FutureBuilder(
        key: ValueKey(file['id']),
        future: Videos.of(store, file),
        initialData: Videos.here(file),
        builder: (context, snap) {
          final poster = snap.data?.$2?.poster;
          return poster == null ? icon(Icons.play_arrow_rounded) : Image.memory(poster, fit: BoxFit.cover, gaplessPlayback: true);
        },
      ));
    } else {
      inside = _coming(file, icon(Icons.image_outlined), () => Loaded<Uint8List>(
        key: ValueKey(file['id']),
        future: store.attachmentBytes(file),
        builder: (context, snap) {
          final b = snap.data;
          return b == null
              ? icon(Icons.image_outlined)
              : Image.memory(b, fit: BoxFit.cover, gaplessPlayback: true, cacheWidth: (width * 3).ceil(), errorBuilder: (_, __, ___) => icon(Icons.image_outlined));
        },
      ));
    }
    return ClipRRect(
      borderRadius: BorderRadius.circular(6),
      child: SizedBox(key: ValueKey('story-thumb-${storyKey(story)}'), width: width, height: h, child: inside),
    );
  }
}
