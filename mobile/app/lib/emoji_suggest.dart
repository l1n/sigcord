// Emoji suggestions above the composer: ":fi" offers 🔥 and the server's
// own, and so does "+:fi", which reacts to the newest message once sent.
// What opens them (Pure.emojiQueryAt), what's offered (emoji_suggestions)
// and what picking one puts in the box are core's, as on the computer.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'emoji.dart' show TwemojiImage;
import 'messages.dart' show PackImage;
import 'store.dart';
import 'suggestion_box.dart';
import 'theme.dart';

class EmojiSuggestions extends StatelessWidget {
  const EmojiSuggestions({super.key, required this.store, required this.header, required this.found, required this.onPick, this.selected});
  final GuildStore store;
  final String header;

  /// Core's list: {label, insert, picture}.
  final List<Json> found;
  final void Function(Json) onPick;
  final int? selected;

  @override
  Widget build(BuildContext context) => SuggestionBox(
        header: header,
        // Three rows and part of a fourth (it scrolls): with the keyboard up
        // on a small phone, the message a "+:" is about stays in view.
        maxHeight: 172,
        selected: selected,
        rows: [
          for (final e in found)
            ListTile(
              dense: true,
              visualDensity: VisualDensity.compact,
              leading: _picture(e['picture'] as Json),
              title: Text(e['label'] as String, maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(color: Palette.header)),
              onTap: () => onPick(e),
            ),
        ],
      );

  Widget _picture(Json p) => p['t'] == 'custom'
      ? PackImage.segment(store, p, 24)
      : TwemojiImage(files: p['files'] as List?, size: 24, text: p['text'] as String?);
}
