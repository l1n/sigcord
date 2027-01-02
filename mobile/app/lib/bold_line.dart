// A phrase of core's with some of it bold (guild_core::lang::Line): the
// name in "Replying to Ada", wherever the language has it.
// ignore: deprecated_member_use
import 'package:flutter/material.dart';

import 'emoji.dart';
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

class BoldLine extends StatelessWidget {
  const BoldLine(this.parts, {super.key, required this.store, this.after = const [], this.style, this.maxLines, this.overflow});

  /// [{text, bold}].
  final List<Json> parts;
  final GuildStore store;

  /// What's after the first bold part: a name's tag.
  final List<Widget> after;
  final TextStyle? style;
  final int? maxLines;
  final TextOverflow? overflow;

  @override
  Widget build(BuildContext context) {
    final size = (DefaultTextStyle.of(context).style.merge(style).fontSize ?? 14) * 1.25;
    // A name may have emoji in it.
    List<InlineSpan> spans(String t) => emojiSpans(store, store.segmentsOf(t) ?? pendingSegments(t), size);
    final name = after.isEmpty ? -1 : parts.indexWhere((p) => p['bold'] == true);
    return Text.rich(
      TextSpan(children: [
        for (final (i, p) in parts.indexed) ...[
          TextSpan(
            style: p['bold'] == true ? TextStyle(color: Palette.text, fontWeight: FontWeight.w700) : null,
            children: spans(p['text'] as String),
          ),
          // As large as the text already: a tag sees to that itself.
          if (i == name)
            for (final w in after) WidgetSpan(alignment: PlaceholderAlignment.middle, child: MediaQuery.withNoTextScaling(child: w)),
        ],
      ]),
      // One text for a screen reader, whatever pictures are in it.
      semanticsLabel: Pure.aloud([for (final p in parts) p['text']].join()),
      style: style,
      maxLines: maxLines,
      overflow: overflow,
    );
  }
}
