// A post from Discord drawn as it is there: its headings, quotes, lists and
// boxes of code, each of the spans rich.dart draws. What's a block is
// core's (guild_core::discord, docs/design/bridges-markdown.md), and the
// desktop's text_blocks.rs draws the same.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'copied.dart';
import 'pure.dart';
import 'rich.dart';
import 'row_sheet.dart';
import 'store.dart';
import 'text_spacing.dart';
import 'theme.dart';

/// A message's `blocks`; none for words alone.
List<Json> blocksOf(Json msg) => ((msg['blocks'] as List?) ?? const []).cast<Json>();

/// How far in each list in a list starts, where its markers stand.
const double _step = 20;

/// What a numbered list's markers take at least: one digit or two, its
/// lines start at the same place.
const double _numbered = 33;

/// The blocks, top to bottom. [words] draws some of the message's spans.
class TextBlocks extends StatelessWidget {
  const TextBlocks({super.key, required this.blocks, required this.edited, required this.words});
  final List<Json> blocks;
  final bool edited;
  final Widget Function(Json block, {TextStyle? style, double emoji, bool edited, bool code}) words;

  static String _shape(Json b) => b['shape'] as String? ?? 'text';
  static bool _quoted(Json b) => b['quote'] == true;

  @override
  Widget build(BuildContext context) {
    final out = <Widget>[];
    for (var i = 0; i < blocks.length;) {
      // One bar beside all that's quoted in a row, where the first of it
      // starts: at the right of one that reads from there.
      var to = i + 1;
      if (_quoted(blocks[i])) {
        while (to < blocks.length && _quoted(blocks[to])) {
          to++;
        }
      }
      final part = Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
        for (var j = i; j < to; j++) _block(context, blocks[j], first: j == 0, last: j == blocks.length - 1),
      ]);
      final right = rightToLeftOf(blocks[i]).firstOrNull ?? false;
      final bar = BorderSide(color: Palette.faint, width: 4);
      out.add(!_quoted(blocks[i])
          ? part
          : Container(
              key: ValueKey('quoted-$i'),
              margin: const EdgeInsets.symmetric(vertical: 2),
              padding: EdgeInsets.only(left: right ? 0 : 10, right: right ? 10 : 0),
              decoration: BoxDecoration(border: right ? Border(right: bar) : Border(left: bar)),
              child: part,
            ));
      i = to;
    }
    return Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: out);
  }

  Widget _block(BuildContext context, Json b, {required bool first, required bool last}) {
    final shape = _shape(b);
    final ends = edited && last;
    TextStyle heading(double size) => TextStyle(fontSize: size, fontWeight: FontWeight.w700, color: Palette.header);
    Widget child = switch (shape) {
      'h1' => words(b, style: heading(23), emoji: 30, edited: ends),
      'h2' => words(b, style: heading(19.5), emoji: 26, edited: ends),
      'h3' => words(b, style: heading(16.5), edited: ends),
      'small' => words(b, style: TextStyle(fontSize: 12.5, color: Palette.muted), emoji: 17, edited: ends),
      'code' => Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
          Container(
            width: double.infinity,
            margin: const EdgeInsets.symmetric(vertical: 4),
            padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 7),
            decoration: BoxDecoration(
              color: Palette.on(context).rail,
              border: Border.all(color: Palette.line),
              borderRadius: BorderRadius.circular(5),
            ),
            child: words(b, code: true),
          ),
          if (ends) words(const {'from': 0, 'to': 0}, edited: true),
        ]),
      _ => words(b, edited: ends),
    };
    if (shape.startsWith('h')) child = Padding(padding: EdgeInsets.only(top: first ? 0 : 8, bottom: 2), child: child);
    final depth = (b['depth'] as num?)?.toInt() ?? 0;
    if (depth == 0) return child;
    // One that reads from the right has its marker there.
    final right = rightToLeftOf(b).firstOrNull ?? false;
    final marker = b['marker'] as String? ?? '';
    final scaler = MediaQuery.textScalerOf(context);
    final step = scaler.scale(_step);
    return Padding(
      padding: EdgeInsetsDirectional.only(start: step * (depth - 1)).resolve(right ? TextDirection.rtl : TextDirection.ltr),
      child: Row(
        textDirection: right ? TextDirection.rtl : TextDirection.ltr,
        crossAxisAlignment: CrossAxisAlignment.baseline,
        textBaseline: TextBaseline.alphabetic,
        children: [
          // (A number of more digits takes the room it needs.)
          ConstrainedBox(
            constraints: BoxConstraints(minWidth: marker.endsWith('.') ? scaler.scale(_numbered) : step),
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 5),
              child: Text(marker, textAlign: TextAlign.end, textDirection: right ? TextDirection.rtl : TextDirection.ltr, style: textAt(context, 15.5).copyWith(height: 1.35, color: Palette.text)),
            ),
          ),
          Expanded(child: child),
        ],
      ),
    );
  }
}

/// A link whose words aren't its address: where it goes, before it opens.
Future<void> showLink(BuildContext context, GuildStore store, String url) {
  final said = Pure.linkWords;
  return showRows<void>(
      context,
      (sheet) => [
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 16, 16, 8),
              child: Text(url, key: const ValueKey('link-address'), style: TextStyle(fontSize: 15, color: Palette.text)),
            ),
            ListTile(
              key: const ValueKey('link-open'),
              leading: Icon(Icons.open_in_new_rounded, color: Palette.muted),
              title: Text(said['open'] as String),
              onTap: () {
                Navigator.pop(sheet);
                openLink(store, url);
              },
            ),
            ListTile(
              key: const ValueKey('link-copy'),
              leading: Icon(Icons.link_rounded, color: Palette.muted),
              title: Text(said['copy'] as String),
              onTap: () {
                Navigator.pop(sheet);
                copyText(url, said['copied'] as String, store.showNotice, what: Copying.link);
              },
            ),
          ]);
}
