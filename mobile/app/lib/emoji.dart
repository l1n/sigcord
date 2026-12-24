// Standard emoji are always drawn with Twemoji (Discord's emoji set) from
// the bundled PNGs, never with the platform's emoji font. Splitting text into
// emoji and the image names to use comes from guild-core (`emoji.segment`,
// `emoji.catalog`); this file only draws.

import 'package:flutter/foundation.dart';
// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'emoji_use.dart' show recentEmojiOf, showCustomizeReactions;
import 'messages.dart' show PackImage;
import 'source_code.dart';
import 'sticker_panel.dart' show StickerPanel;
import 'store.dart';
import 'theme.dart';

/// Copied in from `<repo>/assets/twemoji` by `mobile/build.sh assets`.
const twemojiDir = 'assets/twemoji/72x72/';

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

/// Any string (names, labels, topics) with its emoji drawn as Twemoji.
class EmojiText extends StatelessWidget {
  const EmojiText(this.text, {super.key, required this.store, this.style, this.maxLines, this.overflow, this.emojiSize, this.textAlign});
  final String text;
  final GuildStore store;
  final TextStyle? style;
  final int? maxLines;
  final TextOverflow? overflow;
  final double? emojiSize;
  final TextAlign? textAlign;

  @override
  Widget build(BuildContext context) {
    final st = DefaultTextStyle.of(context).style.merge(style);
    final size = emojiSize ?? (st.fontSize ?? 14) * 1.25;
    final segs = store.segmentsOf(text) ?? pendingSegments(text);
    return Text.rich(
      TextSpan(children: emojiSpans(store, segs, size)),
      style: style,
      maxLines: maxLines,
      overflow: overflow,
      textAlign: textAlign,
    );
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

/// [forReaction]: a pencil opens Customize reactions.
Future<PickedEmoji?> showEmojiPicker(BuildContext context, GuildStore store, {bool allowStickers = false, bool forReaction = false, bool customs = true}) async {
  FocusManager.instance.primaryFocus?.unfocus();
  // Frequently Used (emoji_use.dart), before the sheet so its tabs are set.
  final recent = await recentEmojiOf(store);
  if (!context.mounted) return null;
  return showModalBottomSheet<PickedEmoji>(
    context: context,
    isScrollControlled: true,
    // With the keyboard up for a search it would reach under the status
    // bar (the GIF picker's sheet keeps out of it the same way).
    useSafeArea: true,
    backgroundColor: Palette.sidebar,
    builder: (_) => EmojiPickerSheet(
      store: store,
      allowStickers: allowStickers,
      recent: recent,
      onCustomize: forReaction ? () => showCustomizeReactions(context, store) : null,
      customs: customs,
    ),
  );
}

const _categoryIcons = {
  'People': Icons.emoji_emotions_outlined,
  'Nature': Icons.eco_outlined,
  'Food': Icons.fastfood_outlined,
  'Activities': Icons.sports_basketball_outlined,
  'Travel': Icons.directions_car_outlined,
  'Objects': Icons.lightbulb_outline,
  'Symbols': Icons.emoji_symbols_outlined,
  'Flags': Icons.flag_outlined,
};

/// Discord-style picker: Frequently Used and the server's custom emoji
/// first, then every standard emoji by category, with search by name or
/// :shortcode:.
class EmojiPickerSheet extends StatefulWidget {
  const EmojiPickerSheet({super.key, required this.store, this.allowStickers = false, this.recent = const [], this.onCustomize, this.customs = true});
  final GuildStore store;

  /// Long-pressing a custom emoji sends it as a sticker (composer only).
  final bool allowStickers;

  /// Frequently Used (`recent_emoji`); its tab shows only with some.
  final List<Json> recent;

  /// Customize reactions, from the reaction picker.
  final VoidCallback? onCustomize;

  /// The server's custom emoji are offered: not for a sticker's emoji,
  /// which Signal keeps as standard emoji.
  final bool customs;

  @override
  State<EmojiPickerSheet> createState() => _EmojiPickerSheetState();
}

class _EmojiPickerSheetState extends State<EmojiPickerSheet> with SingleTickerProviderStateMixin {
  final query = TextEditingController();

  /// The core's answer for [foundFor]; only the newest query's counts.
  List<Json> found = const [];
  String? foundFor;
  int _seq = 0;
  late final TabController tabs;
  late final List<String> categories;
  late final bool hasCustom;
  late final bool hasStickers;

  /// The tabs: 'recent', 'server', 'stickers' (each if it has any), then
  /// the categories.
  late final List<String> keys;
  GuildStore get store => widget.store;

  /// The sheet opens on stickers if it was left there, as Discord's;
  /// otherwise on its first tab (Frequently Used, as Signal's opens on
  /// its recents).
  static String? _lastTab;
  int get _stickerTab => keys.indexOf('stickers');
  bool get _onStickers => hasStickers && tabs.index == _stickerTab;

  @override
  void initState() {
    super.initState();
    categories = store.emojiCategories;
    hasCustom = widget.customs && store.emoji.isNotEmpty;
    // Packs installed in your Signal go everywhere, 1:1 chats too.
    hasStickers = widget.allowStickers;
    keys = [if (widget.recent.isNotEmpty) 'recent', if (hasCustom) 'server', if (hasStickers) 'stickers', ...categories];
    tabs = TabController(length: keys.length, vsync: this);
    if (_lastTab == 'stickers' && hasStickers) tabs.index = _stickerTab;
    if (hasStickers && screenshotFlags.contains('stickers')) tabs.index = _stickerTab;
    tabs.addListener(() {
      _lastTab = keys[tabs.index];
      if (!tabs.indexIsChanging && mounted) setState(() {});
    });
  }

  @override
  void dispose() {
    query.dispose();
    tabs.dispose();
    super.dispose();
  }

  void _pick(PickedEmoji e) => Navigator.pop(context, e);

  Future<void> _search() async {
    final q = query.text;
    final seq = ++_seq;
    List<Json> r;
    try {
      r = await searchEmoji(store, q, customs: widget.customs);
    } catch (_) {
      r = const [];
    }
    if (!mounted || seq != _seq) return;
    setState(() {
      found = r;
      foundFor = q;
    });
  }

  @override
  Widget build(BuildContext context) {
    final mq = MediaQuery.of(context);
    final q = query.text.trim().toLowerCase().replaceAll(':', '');
    final server = store.servers.where((s) => s['id'] == store.serverId).firstOrNull;
    return Padding(
      padding: EdgeInsets.only(bottom: mq.viewInsets.bottom),
      child: SafeArea(
        child: SizedBox(
          height: mq.size.height * 0.62,
          child: Column(children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(12, 12, 12, 4),
              child: Row(children: [
                Expanded(
                  child: TextField(
                    controller: query,
                    onChanged: (_) {
                      setState(() {});
                      _search();
                    },
                    decoration: InputDecoration(
                      isDense: true,
                      filled: true,
                      fillColor: Palette.rail,
                      prefixIcon: Icon(Icons.search, color: Palette.muted),
                      hintText: _onStickers ? 'Search stickers by emoji or name' : 'Find the perfect emoji',
                      hintStyle: TextStyle(color: Palette.muted),
                      border: OutlineInputBorder(borderRadius: BorderRadius.circular(10), borderSide: BorderSide.none),
                    ),
                  ),
                ),
                if (widget.onCustomize != null)
                  IconButton(
                    key: const ValueKey('customize-reactions'),
                    tooltip: 'Customize reactions',
                    icon: Icon(Icons.edit_outlined, color: Palette.muted),
                    onPressed: () {
                      Navigator.pop(context);
                      widget.onCustomize!();
                    },
                  ),
              ]),
            ),
            if (q.isEmpty)
              TabBar(
                controller: tabs,
                isScrollable: true,
                tabAlignment: TabAlignment.start,
                dividerColor: Palette.divider,
                indicatorColor: Palette.blurple,
                labelColor: Palette.header,
                unselectedLabelColor: Palette.muted,
                tabs: [
                  if (widget.recent.isNotEmpty) const Tab(height: 40, icon: Icon(Icons.schedule_rounded, size: 22)),
                  if (hasCustom)
                    Tab(
                      height: 40,
                      child: server?['icon_emoji'] != null
                          ? EmojiGlyph(server!['icon_emoji'] as String, store: store, size: 22)
                          : const Icon(Icons.star_rounded, size: 22),
                    ),
                  if (hasStickers) const Tab(height: 40, icon: Icon(Icons.sticky_note_2_outlined, size: 22)),
                  for (final c in categories) Tab(height: 40, icon: Icon(_categoryIcons[c] ?? Icons.circle_outlined, size: 22)),
                ],
              ),
            Expanded(
              child: q.isNotEmpty
                  ? (_onStickers ? _stickers(query.text) : _results())
                  : TabBarView(controller: tabs, children: [
                      if (widget.recent.isNotEmpty) _section('FREQUENTLY USED', widget.recent),
                      if (hasCustom)
                        _section((server?['name'] as String? ?? 'Server').toUpperCase(), store.emoji,
                            footer: widget.allowStickers ? 'Tap to insert. Long-press to send as a sticker.' : null),
                      if (hasStickers) _stickers(),
                      for (final c in categories) _section(c.toUpperCase(), store.catalogIn(c)),
                    ]),
            ),
          ]),
        ),
      ),
    );
  }

  Widget _stickers([String q = '']) => StickerPanel(
        store: store,
        query: q,
        onSend: (st) {
          Navigator.pop(context);
          store.sendSticker(st);
        },
      );

  /// The last answer while the next is on its way; nothing before the first.
  Widget _results() {
    if (found.isEmpty) {
      if (foundFor != query.text) return const SizedBox.shrink();
      return Center(child: Text('No emoji match that search.', style: TextStyle(color: Palette.muted)));
    }
    return _section('RESULTS', found);
  }

  Widget _section(String title, List<Json> items, {String? footer}) {
    return CustomScrollView(slivers: [
      SliverToBoxAdapter(
        child: Padding(
          padding: const EdgeInsets.fromLTRB(14, 10, 14, 6),
          child: Text(title, style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
        ),
      ),
      SliverPadding(
        padding: const EdgeInsets.symmetric(horizontal: 8),
        sliver: SliverGrid.builder(
          gridDelegate: const SliverGridDelegateWithMaxCrossAxisExtent(maxCrossAxisExtent: 48),
          itemCount: items.length,
          itemBuilder: (context, i) => _cell(items[i]),
        ),
      ),
      if (footer != null)
        SliverToBoxAdapter(
          child: Padding(
            padding: const EdgeInsets.all(14),
            child: Text(footer, style: TextStyle(fontSize: 12, color: Palette.muted)),
          ),
        ),
    ]);
  }

  Widget _cell(Json e) {
    if (e['t'] == 'custom') {
      return InkWell(
        borderRadius: BorderRadius.circular(8),
        onTap: () => _pick(PickedEmoji.custom(e)),
        onLongPress: widget.allowStickers
            ? () {
                Navigator.pop(context);
                store.sendSticker(e);
              }
            : null,
        child: Center(child: PackImage.segment(store, e, 32)),
      );
    }
    final sc = e['shortcode'] as String?;
    return Tooltip(
      message: sc != null ? ':$sc:' : (e['name'] as String? ?? e['emoji'] as String),
      child: InkWell(
        borderRadius: BorderRadius.circular(8),
        onTap: () => _pick(PickedEmoji.unicode(e['emoji'] as String)),
        child: Center(child: TwemojiImage(files: e['files'] as List?, size: 32, text: e['emoji'] as String)),
      ),
    );
  }
}

/// About sigcord: the licences, and where the source is ([sourceUrl]; no
/// link while it's empty).
void showAbout(BuildContext context, {String sourceUrl = sourceCodeUrl}) => showAboutDialog(
      context: context,
      applicationName: 'sigcord',
      applicationVersion: '1.0.0',
      applicationLegalese:
          'Discord-style servers, channels, roles and custom emoji on ordinary Signal groups.\n\n$licenceNotice\n\n$twemojiAttribution',
      children: sourceCodeRows(sourceUrl),
    );
