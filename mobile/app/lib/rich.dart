// Message text as guild-core styles it: Discord markdown (bold, italic,
// strikethrough, monospace, spoilers) arrives as spans, each a text, emoji
// or custom-emoji segment with style flags, or a mention. Spoilers are
// hidden until tapped; web links in the text open in the browser; link
// previews show as cards under the message.

import 'dart:typed_data';

import 'package:flutter/gestures.dart';
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'attachments.dart';
import 'emoji.dart';
import 'emoji_info.dart' show showEmojiInfo;
import 'image_viewer.dart' show openViewer, attachmentItem;
import 'messages.dart' show PackImage;
import 'pure.dart';
import 'screen_reader.dart' show SpoilersShown;
import 'steady.dart';
import 'store.dart';
import 'theme.dart';

Color get linkColor => Palette.link;

/// Open a web link, or say why not.
Future<void> openLink(GuildStore store, String url) async {
  // A Signal call link: join it here.
  if (Pure.parseCallLink(url) != null) return store.offerCallLink(url);
  if (!await NativeFiles.openUrl(url)) store.showNotice('Couldn’t open $url');
}

/// A message's spans (or, for old messages, its plain segments).
List<Json> spansOf(Json msg) {
  final spans = ((msg['spans'] as List?) ?? const []).cast<Json>();
  if (spans.isNotEmpty) return spans;
  return [
    for (final s in ((msg['segments'] as List?) ?? const []).cast<Json>()) {'segment': s},
  ];
}

class MessageText extends StatefulWidget {
  const MessageText({
    super.key,
    required this.store,
    required this.spans,
    this.size = 22,
    this.edited = false,
    this.onMention,
    this.maxLines,
    this.groupMentions = const [],
    this.color,
  });
  final GuildStore store;
  final List<Json> spans;

  /// Emoji size (jumbo when the message is only emoji).
  final double size;
  final bool edited;
  final void Function(String aci)? onMention;
  final int? maxLines;

  /// Another than the theme's.
  final Color? color;

  /// @everyone, @here and @role mentions that counted: [{name, color}],
  /// which a span's `group` names by its place.
  final List<Json> groupMentions;

  @override
  State<MessageText> createState() => _MessageTextState();
}

class _MessageTextState extends State<MessageText> {
  final _revealed = <int>{};
  final _recognizers = <GestureRecognizer>[];

  @override
  void dispose() {
    for (final r in _recognizers) {
      r.dispose();
    }
    super.dispose();
  }

  TapGestureRecognizer _tap(VoidCallback f) {
    final r = TapGestureRecognizer()..onTap = f;
    _recognizers.add(r);
    return r;
  }

  @override
  Widget build(BuildContext context) {
    for (final r in _recognizers) {
      r.dispose();
    }
    _recognizers.clear();
    final store = widget.store;
    final size = widget.size;
    final out = <InlineSpan>[];
    final asked = SpoilersShown.of(context);
    final on = Palette.on(context);
    var run = -1;
    var inSpoiler = false;
    for (final span in widget.spans) {
      final seg = (span['segment'] as Json?) ?? const {'t': 'text', 'text': ''};
      final st = (span['style'] as Json?) ?? const {};
      final spoiler = st['spoiler'] == true;
      if (spoiler && !inSpoiler) run++;
      inSpoiler = spoiler;
      final thisRun = run;
      final hidden = spoiler && !asked && !_revealed.contains(thisRun) && !screenshotFlags.contains('spoiler');
      void reveal() => setState(() => _revealed.add(thisRun));

      var style = TextStyle(
        fontWeight: st['bold'] == true ? FontWeight.w700 : null,
        fontStyle: st['italic'] == true ? FontStyle.italic : null,
        decoration: st['strikethrough'] == true ? TextDecoration.lineThrough : null,
      );
      if (st['monospace'] == true) {
        style = style.copyWith(
          fontFamily: 'monospace',
          fontFamilyFallback: const ['Menlo', 'Courier', 'monospace'],
          fontSize: 14,
          backgroundColor: on.rail,
        );
      }
      final mention = span['mention'] as String?;
      if (mention != null) {
        style = style.copyWith(color: Palette.mentionText, fontWeight: FontWeight.w600, backgroundColor: on.wash(Palette.accent, 0x4D));
      }
      if (spoiler) {
        style = hidden
            ? style.copyWith(color: Colors.transparent, backgroundColor: Palette.spoiler)
            : style.copyWith(backgroundColor: Palette.current.dark ? on.wash(Colors.white, 0x1A) : on.wash(Colors.black, 0x0F));
      }

      switch (seg['t']) {
        case 'emoji' || 'custom':
          // A custom emoji opens its card on a tap (emoji_info.dart).
          final img = seg['t'] == 'emoji'
              ? TwemojiImage(files: seg['files'] as List?, size: size, text: seg['text'] as String?)
              : Semantics(
                  label: Pure.spokenEmoji(seg['name'] as String? ?? ''),
                  child: GestureDetector(onTap: () => showEmojiInfo(context, store, seg), child: PackImage.segment(store, seg, size)));
          out.add(WidgetSpan(
            alignment: PlaceholderAlignment.middle,
            child: Padding(
              padding: EdgeInsets.symmetric(horizontal: size * 0.06),
              child: hidden
                  ? GestureDetector(
                      onTap: reveal,
                      child: Container(width: size, height: size, color: Palette.spoiler),
                    )
                  : img,
            ),
          ));
        default:
          final text = seg['text'] as String? ?? '';
          // Links and @everyone, @here and @Role, as core found them
          // (DESIGN.md, The message view): the desktop marks the same.
          final link = span['link'] as String?;
          final group = (span['group'] as num?)?.toInt();
          final groups = widget.groupMentions;
          if (hidden) {
            out.add(TextSpan(text: text, style: style, recognizer: _tap(reveal), semanticsLabel: 'Spoiler, tap to reveal'));
          } else if (mention != null) {
            final on = widget.onMention;
            out.add(TextSpan(text: text, style: style, recognizer: on == null ? null : _tap(() => on(mention))));
          } else if (link != null) {
            out.add(TextSpan(
              text: text,
              style: style.copyWith(color: linkColor, decoration: TextDecoration.underline, decorationColor: linkColor),
              recognizer: _tap(() => openLink(store, link)),
            ));
          } else if (group != null) {
            // In the role's colour; the accent for @everyone and @here.
            final c = group < groups.length ? groups[group]['color'] as int? : null;
            final fg = c == null || c == 0 ? Palette.mentionText : roleColor(c)!;
            out.add(TextSpan(text: text, style: style.copyWith(color: fg, fontWeight: FontWeight.w600, backgroundColor: on.wash(fg, 0x2E))));
          } else {
            out.add(TextSpan(text: text, style: style));
          }
      }
    }
    if (widget.edited) out.add(TextSpan(text: ' (edited)', style: TextStyle(fontSize: 11, color: Palette.muted)));
    return Text.rich(
      TextSpan(children: out),
      maxLines: widget.maxLines,
      overflow: widget.maxLines == null ? null : TextOverflow.ellipsis,
      style: TextStyle(fontSize: 15.5, height: 1.35, color: widget.color ?? Palette.text),
    );
  }
}

/// A link preview (made by the sender's app): title, description, image.
class LinkPreviewCard extends StatelessWidget {
  const LinkPreviewCard({super.key, required this.store, required this.p});
  final GuildStore store;
  final Json p;

  @override
  Widget build(BuildContext context) {
    final url = p['url'] as String? ?? '';
    // The card's words are core's, as the desktop's are: the site, and the
    // title or else the link.
    final title = p['display_title'] as String? ?? url;
    final host = p['host'] as String? ?? '';
    final desc = (p['description'] as String? ?? '').trim();
    final image = p['image'] as Json?;
    final (width, height) = ((image?['width'] as num?)?.toDouble() ?? 0, (image?['height'] as num?)?.toDouble() ?? 0);
    return Padding(
      padding: const EdgeInsets.only(top: 6),
      child: Material(
        color: Palette.on(context).sidebar,
        borderRadius: BorderRadius.circular(6),
        child: Semantics(link: true, child: InkWell(
          borderRadius: BorderRadius.circular(6),
          onTap: () => openLink(store, url),
          child: Container(
            constraints: const BoxConstraints(maxWidth: 360),
            decoration: BoxDecoration(border: Border(left: BorderSide(color: Palette.blurple, width: 4))),
            padding: const EdgeInsets.fromLTRB(12, 10, 12, 10),
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
              if (host.isNotEmpty && title != host)
                Padding(
                  padding: const EdgeInsets.only(bottom: 2),
                  child:
                      Text(host, maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 12, color: Palette.muted)),
                ),
              EmojiText(title,
                  store: store,
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(fontSize: 15, fontWeight: FontWeight.w700, color: linkColor)),
              if (desc.isNotEmpty) ...[
                const SizedBox(height: 4),
                EmojiText(desc,
                    store: store,
                    maxLines: 3,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(fontSize: 13.5, color: Palette.text)),
              ],
              if (image != null)
                Padding(
                  padding: const EdgeInsets.only(top: 8),
                  child: Loaded<Uint8List>(
                    key: ValueKey(image['id']),
                    future: store.attachmentBytes(image),
                    builder: (context, snap) {
                      final id = image['id'] as String? ?? '';
                      // In its box from the first frame, as a message's own
                      // is; one that can't be had takes no room.
                      final said = width > 0 && height > 0 ? Size(width, height) : null;
                      const max = Size(double.infinity, 180);
                      final b = snap.data;
                      if (b == null) {
                        if (snap.connectionState == ConnectionState.done) PictureSizes.none(id);
                        return PictureBox(size: PictureSizes.of(id, said, max) ?? Size.zero);
                      }
                      // The picture opens in the viewer (Open link is there),
                      // as Discord's embeds do; the rest of the card opens the page.
                      return Semantics(button: true, label: Pure.spoken('picture'), child: GestureDetector(
                        key: const ValueKey('preview-image'),
                        onTap: () => openViewer(context, store, [attachmentItem(store, image, thumb: b, link: url)]),
                        child: ClipRRect(
                          borderRadius: BorderRadius.circular(4),
                          child: Semantics(image: true, child: SteadyImage(b, id: id, said: said, max: max, error: (_) => const SizedBox())),
                        ),
                      ));
                    },
                  ),
                ),
            ]),
          ),
        )),
      ),
    );
  }
}
