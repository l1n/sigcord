// Standard emoji are always drawn with Twemoji (Discord's emoji set) from
// the bundled PNGs, never with the platform's emoji font. Splitting text into
// emoji and the image names to use comes from guild-core (`emoji.segment`,
// `emoji.catalog`); this file only draws.

import 'package:flutter/foundation.dart';
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'emoji_use.dart' show showCustomizeReactions;
import 'expressions.dart' show Expression, pickExpression;
import 'messages.dart' show PackImage;
import 'pure.dart';
import 'source_code.dart';
import 'store.dart';
import 'theme.dart';

/// Copied in from `<repo>/assets/twemoji` by `mobile/build.sh assets`.
const twemojiDir = 'assets/twemoji/72x72/';

// Not translated: the licence's own credit, and its text.
const twemojiAttribution = 'Emoji graphics: Twemoji, © Twitter, Inc and other contributors, '
    'licensed under CC-BY 4.0 (creativecommons.org/licenses/by/4.0). Source: github.com/jdecked/twemoji';

class Twemoji {
  static Set<String>? _bundled;

  /// Reads the asset manifest once so [pick] can skip names that aren't
  /// bundled (a few ZWJ sequences only exist under their second name).
  static Future<void> load() async {
    try {
      final m = await AssetManifest.loadFromAssetBundle(rootBundle);
      _bundled = {
        for (final a in m.listAssets())
          if (a.startsWith(twemojiDir)) a.substring(twemojiDir.length)
      };
    } catch (_) {
      _bundled = null;
    }
  }

  /// The first of [files] that is bundled. Before [load], the first name.
  static String? pick(List<dynamic>? files) {
    if (files == null || files.isEmpty) return null;
    final b = _bundled;
    if (b == null || b.isEmpty) return files.first as String;
    for (final f in files) {
      if (b.contains(f)) return f as String;
    }
    return null;
  }

  /// Registers the CC-BY 4.0 graphics licence with Flutter's licence page.
  static void registerLicense() {
    LicenseRegistry.addLicense(() async* {
      String text;
      try {
        text = await rootBundle.loadString('assets/twemoji/LICENSE-GRAPHICS');
      } catch (_) {
        text = twemojiAttribution;
      }
      // Not translated: as above.
      yield LicenseEntryWithLineBreaks(['Twemoji graphics'], '$twemojiAttribution\n\n$text');
    });
  }
}

/// One Twemoji image. If there's no image for the emoji (newer than the
/// bundled Twemoji), shows a neutral placeholder rather than the system font.
class TwemojiImage extends StatelessWidget {
  const TwemojiImage({super.key, required this.files, required this.size, this.text});
  final List<dynamic>? files;
  final double size;
  final String? text;

  @override
  Widget build(BuildContext context) {
    final f = Twemoji.pick(files);
    final placeholder = Container(
      width: size,
      height: size,
      decoration: BoxDecoration(color: Palette.input, borderRadius: BorderRadius.circular(size / 4)),
    );
    if (f == null) return Semantics(label: text, child: placeholder);
    // Decode straight to the pixel size it's drawn at: sharp, small in the
    // image cache, and no mipmapped sampling (which the Android emulator's
    // GLES translation fails on, blanking whole frames).
    final px = (size * MediaQuery.devicePixelRatioOf(context)).ceil();
    return Semantics(
      label: text,
      child: Image.asset(
        '$twemojiDir$f',
        width: size,
        height: size,
        cacheWidth: px,
        cacheHeight: px,
        filterQuality: FilterQuality.low,
        gaplessPlayback: true,
        // Its emoji is its label: "image" after each says nothing more.
        excludeFromSemantics: true,
        errorBuilder: (_, __, ___) => placeholder,
      ),
    );
  }
}

/// Could this grapheme be an emoji? Only used to decide whether a string
/// needs segmenting at all, and to hold space while it's being segmented;
/// guild-core makes the real decision.
bool maybeEmojiGrapheme(String g) {
  for (final u in g.codeUnits) {
    if (u >= 0xD800 && u <= 0xDBFF) return true; // astral: most emoji
    if (u == 0xFE0F || u == 0x20E3 || u == 0x200D) return true;
    if (u >= 0x2190 && u <= 0x2BFF) return true; // arrows, symbols, dingbats
    if (u == 0x3030 || u == 0x303D || u == 0x3297 || u == 0x3299 || u == 0x00A9 || u == 0x00AE) return true;
  }
  return false;
}

bool maybeHasEmoji(String text) => text.characters.any(maybeEmojiGrapheme);

/// Stand-in segments while guild-core segments [text]: possible emoji
/// become empty boxes (never system-font glyphs).
List<Json> pendingSegments(String text) {
  final out = <Json>[];
  final buf = StringBuffer();
  for (final g in text.characters) {
    if (maybeEmojiGrapheme(g)) {
      if (buf.isNotEmpty) out.add({'t': 'text', 'text': buf.toString()});
      buf.clear();
      out.add({'t': 'pending'});
    } else {
      buf.write(g);
    }
  }
  if (buf.isNotEmpty) out.add({'t': 'text', 'text': buf.toString()});
  return out;
}

/// Spans for core segments: text, Twemoji, or a server's custom emoji.
List<InlineSpan> emojiSpans(GuildStore store, List<Json> segs, double size) => [
      for (final s in segs)
        switch (s['t']) {
          'emoji' => WidgetSpan(
              alignment: PlaceholderAlignment.middle,
              child: Padding(
                padding: EdgeInsets.symmetric(horizontal: size * 0.06),
                child: TwemojiImage(files: s['files'] as List?, size: size, text: s['text'] as String?),
              ),
            ),
          'custom' => WidgetSpan(
              alignment: PlaceholderAlignment.middle,
              child: Padding(
                padding: EdgeInsets.symmetric(horizontal: size * 0.06),
                child: PackImage.segment(store, s, size),
              ),
            ),
          'pending' => WidgetSpan(alignment: PlaceholderAlignment.middle, child: SizedBox(width: size * 1.12, height: size)),
          _ => TextSpan(text: s['text'] as String? ?? ''),
        },
    ];

/// [text] as it's read out: a server's own emoji by name (":owl:" is read
/// colon by colon).
String spokenSegments(String text, List<Json> segs) => !segs.any((s) => s['t'] == 'custom')
    ? text
    : [for (final s in segs) s['t'] == 'custom' ? ' ${Pure.spokenEmoji(s['name'] as String? ?? '')} ' : s['text'] ?? ''].join().trim();

/// Which way [text] is read, if it has Arabic or Hebrew in it: core says by
/// its first letter (docs/design/right-to-left.md). Null for all other text,
/// which goes the app's way; core isn't asked about it.
TextDirection? directionOf(String text) {
  bool maybe(int u) => u >= 0x590 && u < 0x900 || u >= 0xD802 && u < 0xD83C || u >= 0xFB1D && u < 0xFF00;
  if (!text.codeUnits.any(maybe)) return null;
  return Pure.fromRight(text) ? TextDirection.rtl : TextDirection.ltr;
}

/// Any string (names, labels, topics) with its emoji drawn as Twemoji.
class EmojiText extends StatelessWidget {
  const EmojiText(this.text, {super.key, required this.store, this.style, this.maxLines, this.overflow, this.emojiSize, this.textAlign, this.ours = false});
  final String text;
  final GuildStore store;
  final TextStyle? style;
  final int? maxLines;
  final TextOverflow? overflow;
  final double? emojiSize;
  final TextAlign? textAlign;

  /// A phrase of ours with a name in it ("… is typing"): it goes the app's
  /// way, whatever the name it begins with.
  final bool ours;

  @override
  Widget build(BuildContext context) {
    final st = DefaultTextStyle.of(context).style.merge(style);
    final size = emojiSize ?? (st.fontSize ?? 14) * 1.25;
    final segs = store.segmentsOf(text) ?? pendingSegments(text);
    final direction = ours ? null : directionOf(text);
    final shown = Text.rich(
      TextSpan(children: emojiSpans(store, segs, size)),
      textDirection: direction,
      // One text for a screen reader: its pictures split it into pieces.
      semanticsLabel: spokenSegments(text, segs),
      style: style,
      maxLines: maxLines,
      overflow: overflow,
      textAlign: textAlign,
    );
    if (direction != TextDirection.rtl || textAlign != null || DefaultTextStyle.of(context).textAlign != null) return shown;
    // On one row it stays where names are, at the left. It starts at the
    // right where it takes more, and so all the width.
    return Align(alignment: Alignment.topLeft, widthFactor: 1, heightFactor: 1, child: shown);
  }
}

/// A single standard emoji (quick reactions, the owner crown) as Twemoji.
class EmojiGlyph extends StatelessWidget {
  const EmojiGlyph(this.emoji, {super.key, required this.store, required this.size});
  final String emoji;
  final GuildStore store;
  final double size;

  @override
  Widget build(BuildContext context) {
    final segs = store.segmentsOf(emoji);
    final seg = segs != null && segs.length == 1 ? segs.first : null;
    if (seg == null || seg['t'] != 'emoji') return SizedBox(width: size, height: size);
    return TwemojiImage(files: seg['files'] as List?, size: size, text: emoji);
  }
}

// ------------------------------------------------------------------ picker

/// Picker search, asked of core (`emoji.search`), which the computer asks
/// too, so both list the same emoji in the same order: the server's custom
/// emoji first (`t: custom`; only in a server, as the picker shows them),
/// then standard ones (catalog entries), each by how well the name or
/// shortcode matches. Nothing for an empty query (core's rule too).
Future<List<Json>> searchEmoji(GuildStore store, String query, {int limit = 400, bool customs = true}) async {
  final server = store.isHome || !customs ? null : store.serverId;
  final found = await store.guild.call('emoji.search', {'query': query, if (server != null) 'server': server, 'limit': limit});
  return (found as List).cast<Json>();
}

/// What the picker returns: a standard emoji or one of the server's.
class PickedEmoji {
  const PickedEmoji.unicode(String this.text) : custom = null;
  const PickedEmoji.custom(Json this.custom) : text = null;
  final String? text;
  final Json? custom;

  /// The `emoji` param for the `react` call.
  Json get reaction => custom != null ? {'t': 'custom', 'v': custom!['name']} : {'t': 'unicode', 'v': text};

  /// What to put in the composer.
  String get insertText => custom != null ? ':${custom!['name']}:' : text!;
}

/// The emoji alone, for a reaction or a form. [forReaction]: a pencil opens
/// Customize reactions.
Future<PickedEmoji?> showEmojiPicker(BuildContext context, GuildStore store, {bool forReaction = false, bool customs = true}) async =>
    (await pickExpression(context, store,
            choices: const [Expression.emoji], customs: customs, onCustomize: forReaction ? () => showCustomizeReactions(context, store) : null))
        ?.emoji;

/// About sigcord: the licences, and where the source is ([sourceUrl]; no
/// link while it's empty).
void showAbout(BuildContext context, {String sourceUrl = sourceCodeUrl}) => showAboutDialog(
      context: context,
      applicationName: 'sigcord',
      applicationVersion: '1.0.0',
      applicationLegalese:
          '${Pure.appWords['what_it_is']}\n\n'
          '${Pure.independence['full']}\n\n$licenceNotice\n\n$twemojiAttribution',
      children: sourceCodeRows(sourceUrl),
    );
