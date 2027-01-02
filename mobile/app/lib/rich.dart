// Message text as guild-core styles it: Discord markdown (bold, italic,
// underline, strikethrough, monospace, spoilers) arrives as spans, each a
// text, emoji or custom-emoji segment with style flags, or a mention.
// Spoilers are hidden until tapped; web links in the text open in the
// browser; link previews show as cards under the message. A post from
// Discord has blocks of them (text_blocks.dart).

import 'dart:typed_data';

import 'package:flutter/gestures.dart';
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'attachments.dart';
import 'card_video.dart';
import 'emoji.dart';
import 'emoji_info.dart' show showEmojiInfo;
import 'image_viewer.dart' show openViewer, attachmentItem;
import 'messages.dart' show PackImage;
import 'pure.dart';
import 'screen_reader.dart' show SpoilersShown;
import 'steady.dart';
import 'store.dart';
import 'text_blocks.dart';
import 'text_spacing.dart';
import 'theme.dart';

Color get linkColor => Palette.link;

/// Open a web link, or say why not.
Future<void> openLink(GuildStore store, String url) async {
  // A Signal call link: join it here.
  if (Pure.parseCallLink(url) != null) return store.offerCallLink(url);
  if (!await NativeFiles.openUrl(url)) store.showNotice(Pure.chatLine('not_opened', {'link': url}));
}

/// A message's spans (or, for old messages, its plain segments).
List<Json> spansOf(Json msg) {
  final spans = ((msg['spans'] as List?) ?? const []).cast<Json>();
  if (spans.isNotEmpty) return spans;
  return [
    for (final s in ((msg['segments'] as List?) ?? const []).cast<Json>()) {'segment': s},
  ];
}

/// The message's `right_to_left`: for each line of its text, whether it
/// starts at the right edge. Empty for a text without Arabic or Hebrew
/// (docs/design/right-to-left.md).
List<bool> rightToLeftOf(Json msg) => ((msg['right_to_left'] as List?) ?? const []).cast<bool>();

class MessageText extends StatefulWidget {
  const MessageText({
    super.key,
    required this.store,
    required this.spans,
    this.rightToLeft = const [],
    this.blocks = const [],
    this.size = 22,
    this.edited = false,
    this.onMention,
    this.maxLines,
    this.groupMentions = const [],
    this.color,
    this.style,
  });
  final GuildStore store;
  final List<Json> spans;
  final List<bool> rightToLeft;

  /// The message's `blocks`, which the spans stand in: for all of the text,
  /// not for one that's cut off after so many lines.
  final List<Json> blocks;

  /// Emoji size (jumbo when the message is only emoji).
  final double size;
  final bool edited;
  final void Function(String aci)? onMention;
  final int? maxLines;

  /// Another than the theme's.
  final Color? color;

  /// What's its own of a heading or small text.
  final TextStyle? style;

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
    if (widget.blocks.isNotEmpty) {
      return TextBlocks(
        blocks: widget.blocks,
        edited: widget.edited,
        words: (b, {style, emoji = 22, edited = false, code = false}) => MessageText(
          store: store,
          spans: widget.spans.sublist((b['from'] as num).toInt(), (b['to'] as num).toInt()),
          // Code is as it was typed.
          rightToLeft: code ? const [] : rightToLeftOf(b),
          size: emoji,
          edited: edited,
          onMention: widget.onMention,
          groupMentions: widget.groupMentions,
          color: widget.color,
          style: style,
        ),
      );
    }
    final size = widget.size;
    // Its lines, where they don't all start at the same edge; else all of
    // it in one.
    final lines = <List<InlineSpan>>[[]];
    final bothWays = widget.rightToLeft.isNotEmpty;
    void add(String text, InlineSpan Function(String) span) {
      if (!bothWays) return lines.last.add(span(text));
      for (final (i, part) in text.split('\n').indexed) {
        if (i > 0) lines.add([]);
        if (part.isNotEmpty) lines.last.add(span(part));
      }
    }

    // What's round a mention, a link or code doesn't change how it reads,
    // nor does it change that.
    String apart(String text) => bothWays ? '\u2068$text\u2069' : text;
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

      final struck = st['strikethrough'] == true, under = st['underline'] == true;
      TextDecoration ruled(bool under) => TextDecoration.combine([if (struck) TextDecoration.lineThrough, if (under) TextDecoration.underline]);
      var style = TextStyle(
        fontWeight: st['bold'] == true ? FontWeight.w700 : null,
        fontStyle: st['italic'] == true ? FontStyle.italic : null,
        decoration: struck || under ? ruled(under) : null,
      );
      if (st['monospace'] == true) {
        style = style.copyWith(
          fontFamily: 'monospace',
          fontFamilyFallback: const ['Menlo', 'Courier', 'monospace'],
          fontSize: (widget.style?.fontSize ?? 15.5) * 0.9,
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
          lines.last.add(WidgetSpan(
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
          final alone = mention != null || link != null || group != null || st['monospace'] == true;
          String said(String part) => alone ? apart(part) : part;
          if (hidden) {
            add(text, (t) => TextSpan(text: said(t), style: style, recognizer: _tap(reveal), semanticsLabel: Pure.chat('message', 'spoiler')));
          } else if (mention != null) {
            final on = widget.onMention;
            add(text, (t) => TextSpan(text: said(t), style: style, recognizer: on == null ? null : _tap(() => on(mention))));
          } else if (link != null) {
            add(
              text,
              (t) => TextSpan(
                text: said(t),
                style: style.copyWith(color: linkColor, decoration: ruled(true), decorationColor: linkColor),
                // Under other words: where it goes is said first.
                recognizer: _tap(() => span['masked'] == true ? showLink(context, store, link) : openLink(store, link)),
              ),
            );
          } else if (group != null) {
            // In the role's colour; the accent for @everyone and @here.
            final c = group < groups.length ? groups[group]['color'] as int? : null;
            final fg = c == null || c == 0 ? Palette.mentionText : roleColor(c)!;
            add(text, (t) => TextSpan(text: said(t), style: style.copyWith(color: fg, fontWeight: FontWeight.w600, backgroundColor: on.wash(fg, 0x2E))));
          } else {
            add(text, (t) => TextSpan(text: said(t), style: style));
          }
      }
    }
    if (widget.edited) lines.last.add(TextSpan(text: ' ${apart(Pure.chat('message', 'edited'))}', style: TextStyle(fontSize: 11, color: Palette.muted)));
    final color = widget.color ?? widget.style?.color ?? Palette.text;
    Widget text(List<InlineSpan> spans, TextDirection? direction) => Text.rich(
          TextSpan(children: spans),
          textDirection: direction,
          maxLines: widget.maxLines,
          overflow: widget.maxLines == null ? null : TextOverflow.ellipsis,
          style: textAt(context, widget.style?.fontSize ?? 15.5)
              .copyWith(height: 1.35, fontWeight: widget.style?.fontWeight, color: color, decorationColor: color),
        );
    if (!bothWays) return text(lines.single, null);
    return _lines(lines, text);
  }

  /// Each run of lines that start at one edge is a text by itself, as
  /// Android has each paragraph. Cut off after so many, they're one text,
  /// by the first.
  Widget _lines(List<List<InlineSpan>> lines, Widget Function(List<InlineSpan>, TextDirection) text) {
    final right = widget.rightToLeft;
    bool at(int line) => right[widget.maxLines != null ? 0 : line.clamp(0, right.length - 1)];
    final blocks = <Widget>[];
    for (var from = 0, to = 1; to <= lines.length; to++) {
      if (to < lines.length && at(to) == at(from)) continue;
      final spans = [
        for (var i = from; i < to; i++) ...[if (i > from) const TextSpan(text: '\n'), ...lines[i]],
      ];
      blocks.add(at(from)
          ? Align(alignment: Alignment.centerRight, heightFactor: 1, child: text(spans, TextDirection.rtl))
          : text(spans, TextDirection.ltr));
      from = to;
    }
    return blocks.length == 1 ? blocks.single : Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: blocks);
  }
}

/// A link preview (made by the sender's app): title, description, image.
class LinkPreviewCard extends StatelessWidget {
  const LinkPreviewCard({super.key, required this.store, required this.p, this.video});
  final GuildStore store;
  final Json p;

  /// The message whose video goes in it, in the still's place.
  final Json? video;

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
              if (video case final v?)
                Padding(padding: const EdgeInsets.only(top: 8), child: CardVideo(store: store, msg: v, still: image, title: title))
              else if (image != null)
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
