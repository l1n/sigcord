// The expression panel: Emoji, GIFs and Stickers behind three labels, each
// with its own search (see DESIGN.md, The expression panel). In a chat it
// takes the keyboard's place under the message box (panel_dock.dart); for a
// reaction, a role's badge or a sticker on the map it's a sheet that gives
// back what was picked ([pickExpression]).
//
// What's in it, in what order, and its words are core's (guild_core::picker,
// emoji and gif_words); this draws it.

import 'dart:async';
import 'dart:math' as math;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show HapticFeedback;

import 'emoji.dart';
import 'emoji_use.dart' show recentEmojiOf;
import 'gifs.dart' show GifPanel, SendGif;
import 'messages.dart' show PackImage;
import 'panel_image.dart';
import 'pure.dart';
import 'section_scroll.dart';
import 'sticker_hold.dart';
import 'sticker_maker.dart' show showStickerMaker;
import 'sticker_panel.dart' show StickerManagePage, stickerSeg;
import 'store.dart';
import 'theme.dart';

enum Expression {
  emoji,
  gifs,
  stickers;

  String get label => Pure.pickerWords[name] as String;
  String get hint => Pure.pickerWords['search_$name'] as String;
  static Expression named(Object? n) => values.where((e) => e.name == n).firstOrNull ?? emoji;
}

/// What was picked: one of these.
class PickedExpression {
  const PickedExpression.emoji(PickedEmoji this.emoji) : sticker = null;
  const PickedExpression.sticker(Json this.sticker) : emoji = null;
  final PickedEmoji? emoji;

  /// {pack_id, pack_key, sticker_id, fallback}, as `sendSticker` takes it.
  final Json? sticker;
}

/// Choose one, tell me which: the panel as a sheet, with [choices] of
/// Emoji and Stickers (GIFs only go to a chat), closing on a pick. Null
/// when it's put away. [customs]: the server's emoji are offered.
Future<PickedExpression?> pickExpression(BuildContext context, GuildStore store,
    {List<Expression> choices = const [Expression.stickers, Expression.emoji], bool customs = true, VoidCallback? onCustomize}) async {
  FocusManager.instance.primaryFocus?.unfocus();
  // Frequently Used (emoji_use.dart), before the sheet so it opens whole.
  final recent = choices.contains(Expression.emoji) ? await recentEmojiOf(store) : const <Json>[];
  if (!context.mounted) return null;
  return _sheet<PickedExpression>(
    context,
    (ctx) => ExpressionPanel(
      store: store,
      choices: choices,
      recent: recent,
      customs: customs,
      onCustomize: onCustomize == null
          ? null
          : () {
              Navigator.pop(ctx);
              onCustomize();
            },
      onEmoji: (e) => Navigator.pop(ctx, PickedExpression.emoji(e)),
      onSticker: (s) => Navigator.pop(ctx, PickedExpression.sticker(s)),
    ),
  );
}

/// GIFs alone, for /giphy: a tap sends and closes.
Future<void> showGifPicker(BuildContext context, GuildStore store, {String query = ''}) => _sheet<void>(
      context,
      (ctx) => ExpressionPanel(store: store, choices: const [Expression.gifs], query: query, onGif: () => Navigator.pop(ctx)),
    );

Future<T?> _sheet<T>(BuildContext context, Widget Function(BuildContext) panel) => showModalBottomSheet<T>(
      context: context,
      isScrollControlled: true,
      // With the keyboard up for a search it would reach under the status
      // bar.
      useSafeArea: true,
      backgroundColor: Palette.sidebar,
      builder: (ctx) {
        final mq = MediaQuery.of(ctx);
        return Padding(
          padding: EdgeInsets.only(bottom: mq.viewInsets.bottom),
          child: SafeArea(child: SizedBox(height: mq.size.height * 0.62, child: panel(ctx))),
        );
      },
    );

class ExpressionPanel extends StatefulWidget {
  const ExpressionPanel({
    super.key,
    required this.store,
    this.choices = Expression.values,
    this.initial,
    this.recent,
    this.customs = true,
    this.query = '',
    this.docked = false,
    this.onEmoji,
    this.onSticker,
    this.onGif,
    this.sendGif,
    this.onChoice,
    this.onSearching,
    this.onBackspace,
    this.onCustomize,
  });
  final GuildStore store;

  /// In the order they show; one alone has no labels, and its search box
  /// is always there.
  final List<Expression> choices;
  final Expression? initial;

  /// Frequently Used, if it's been read already.
  final List<Json>? recent;

  /// The server's custom emoji are offered: not for a sticker's emoji,
  /// which Signal keeps as standard emoji.
  final bool customs;

  /// Searched for at once.
  final String query;

  /// Under a message box: it remembers where each choice was left.
  final bool docked;

  final void Function(PickedEmoji)? onEmoji;
  final void Function(Json sticker)? onSticker;

  /// A GIF went (the panel sends those itself, to the open chat, or as
  /// [sendGif] does).
  final VoidCallback? onGif;
  final SendGif? sendGif;
  final void Function(Expression)? onChoice;

  /// The search box opened or closed, and with it the keyboard.
  final void Function(bool)? onSearching;

  /// Takes back what's before the cursor in the message box.
  final VoidCallback? onBackspace;

  /// Customize reactions, from the reaction picker.
  final VoidCallback? onCustomize;

  @override
  State<ExpressionPanel> createState() => ExpressionPanelState();
}

class ExpressionPanelState extends State<ExpressionPanel> {
  GuildStore get store => widget.store;
  late Expression choice = widget.choices.contains(widget.initial) ? widget.initial! : widget.choices.first;
  bool get _alone => widget.choices.length == 1;
  bool _searching = false;

  /// Each choice's own search.
  late final Map<Expression, TextEditingController> _queries = {for (final c in Expression.values) c: TextEditingController(text: widget.query)};
  final _focus = FocusNode();

  @override
  void initState() {
    super.initState();
    if (widget.query.isNotEmpty) _searching = true;
    _focus.addListener(_searchFocus);
  }

  /// The keyboard's here for the search, or a search is still open without
  /// it.
  void _searchFocus() => widget.onSearching?.call(_focus.hasFocus || _searching);

  @override
  void didUpdateWidget(ExpressionPanel oldWidget) {
    super.didUpdateWidget(oldWidget);
    // An edit takes no GIF, say.
    if (!widget.choices.contains(choice)) choice = widget.choices.first;
  }

  @override
  void dispose() {
    for (final q in _queries.values) {
      q.dispose();
    }
    _focus.dispose();
    super.dispose();
  }

  void choose(Expression c) {
    if (c == choice) return;
    setState(() => choice = c);
    widget.onChoice?.call(c);
  }

  void search(bool on) {
    if (on == _searching) return;
    setState(() {
      _searching = on;
      if (!on) _queries[choice]!.clear();
    });
    if (on) {
      _focus.requestFocus();
    } else {
      _focus.unfocus();
      widget.onSearching?.call(false);
    }
  }

  @override
  Widget build(BuildContext context) => Material(
        color: Palette.sidebar,
        child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          if (_alone || _searching) _searchBox() else _labels(),
          Expanded(
            child: ValueListenableBuilder(
              key: ValueKey(choice),
              valueListenable: _queries[choice]!,
              builder: (context, v, _) => switch (choice) {
                Expression.emoji => EmojiChoice(
                    store: store, query: v.text, recent: widget.recent, customs: widget.customs, place: _place, onPick: (e) => widget.onEmoji?.call(e)),
                Expression.gifs => GifPanel(store: store, query: v.text, onSent: () => widget.onGif?.call(), send: widget.sendGif),
                Expression.stickers => StickerChoice(store: store, query: v.text, place: _place, onPick: (s) => widget.onSticker?.call(s)),
              },
            ),
          ),
        ]),
      );

  /// A place for each choice, and each server (its own come first there).
  String? get _place => widget.docked ? '${choice.name} ${store.serverId ?? ''}' : null;

  Widget _labels() {
    final w = Pure.pickerWords;
    return SizedBox(
      height: 44,
      child: Row(children: [
        IconButton(
          key: const ValueKey('expression-search'),
          tooltip: choice.hint,
          icon: Icon(Icons.search_rounded, color: Palette.muted),
          onPressed: () => search(true),
        ),
        Expanded(
          child: Row(mainAxisAlignment: MainAxisAlignment.center, children: [
            for (final c in widget.choices)
              Flexible(
                child: Semantics(
                  button: true,
                  selected: c == choice,
                  child: InkWell(
                    key: ValueKey('expression-${c.name}'),
                    borderRadius: BorderRadius.circular(18),
                    onTap: () => choose(c),
                    child: Container(
                      height: 36,
                      padding: const EdgeInsets.symmetric(horizontal: 14),
                      alignment: Alignment.center,
                      decoration: BoxDecoration(color: c == choice ? Palette.hoverStrong : null, borderRadius: BorderRadius.circular(18)),
                      // Whole at any text size, and all three alike: they
                      // share a line.
                      child: FittedBox(
                        fit: BoxFit.scaleDown,
                        child: Text(c.label, textScaler: MediaQuery.textScalerOf(context).clamp(maxScaleFactor: 1.3), style: TextStyle(fontSize: 14.5, fontWeight: FontWeight.w700, color: c == choice ? Palette.header : Palette.muted)),
                      ),
                    ),
                  ),
                ),
              ),
          ]),
        ),
        if (widget.onBackspace != null && choice == Expression.emoji)
          IconButton(
            tooltip: MaterialLocalizations.of(context).deleteButtonTooltip,
            icon: Icon(Icons.backspace_outlined, size: 20, color: Palette.muted),
            onPressed: widget.onBackspace,
          )
        else if (choice == Expression.stickers)
          IconButton(
            key: const ValueKey('manage-stickers'),
            tooltip: w['manage'] as String,
            icon: Icon(Icons.settings_outlined, color: Palette.muted),
            onPressed: () => StickerChoice.manage(context, store),
          )
        else
          const SizedBox(width: 48),
      ]),
    );
  }

  Widget _searchBox() {
    final q = _queries[choice]!;
    return Padding(
      padding: const EdgeInsets.fromLTRB(8, 6, 8, 2),
      child: Row(children: [
        if (!_alone)
          IconButton(
            tooltip: MaterialLocalizations.of(context).backButtonTooltip,
            icon: Icon(Icons.arrow_back_rounded, color: Palette.muted),
            onPressed: () => search(false),
          ),
        Expanded(
          child: TextField(
            controller: q,
            focusNode: _focus,
            textInputAction: TextInputAction.search,
            decoration: InputDecoration(
              isDense: true,
              filled: true,
              fillColor: Palette.rail,
              prefixIcon: Icon(Icons.search_rounded, color: Palette.muted),
              suffixIcon: ValueListenableBuilder(
                valueListenable: q,
                builder: (context, v, _) => v.text.isEmpty
                    ? const SizedBox.shrink()
                    : IconButton(tooltip: Pure.pickerWords['clear_search'] as String, icon: const Icon(Icons.close_rounded), onPressed: q.clear),
              ),
              hintText: choice.hint,
              hintMaxLines: 1,
              hintStyle: TextStyle(color: Palette.muted, overflow: TextOverflow.ellipsis),
              border: OutlineInputBorder(borderRadius: BorderRadius.circular(10), borderSide: BorderSide.none),
            ),
          ),
        ),
        if (widget.onCustomize != null)
          IconButton(
            key: const ValueKey('customize-reactions'),
            tooltip: Pure.chat('emoji', 'customize'),
            icon: Icon(Icons.edit_outlined, color: Palette.muted),
            onPressed: widget.onCustomize,
          ),
      ]),
    );
  }
}

Widget _note(String text) => Center(
      child: Padding(padding: const EdgeInsets.all(20), child: Text(text, textAlign: TextAlign.center, style: TextStyle(color: Palette.muted))),
    );

// ------------------------------------------------------------------- emoji

const _categoryIcons = {
  'people': Icons.emoji_emotions_outlined,
  'nature': Icons.eco_outlined,
  'food': Icons.fastfood_outlined,
  'activities': Icons.sports_basketball_outlined,
  'travel': Icons.directions_car_outlined,
  'objects': Icons.lightbulb_outline,
  'symbols': Icons.emoji_symbols_outlined,
  'flags': Icons.flag_outlined,
};

/// Frequently Used, the server's own, then every standard emoji by
/// category, in one scroll; or what [query] finds.
class EmojiChoice extends StatefulWidget {
  const EmojiChoice({super.key, required this.store, required this.query, required this.onPick, this.recent, this.customs = true, this.place});
  final GuildStore store;
  final String query;
  final List<Json>? recent;
  final bool customs;
  final String? place;
  final void Function(PickedEmoji) onPick;

  @override
  State<EmojiChoice> createState() => _EmojiChoiceState();
}

class _EmojiChoiceState extends State<EmojiChoice> {
  GuildStore get store => widget.store;

  /// As they were when this opened: a pick doesn't move what's under the
  /// finger.
  late List<ScrollSection> _all = _sections(widget.recent ?? const []);
  List<Json> found = const [];

  /// The query [found] answers; only the newest one's counts.
  String? foundFor;
  int _seq = 0;

  @override
  void initState() {
    super.initState();
    if (widget.recent == null) _readRecent();
    if (widget.query.isNotEmpty) _search();
  }

  Future<void> _readRecent() async {
    final r = await recentEmojiOf(store);
    if (mounted && r.isNotEmpty) setState(() => _all = _sections(r));
  }

  @override
  void didUpdateWidget(EmojiChoice oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.query != widget.query) _search();
  }

  Future<void> _search() async {
    final q = widget.query;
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

  ScrollSection _section(String key, String title, Widget? icon, List<Json> items) =>
      ScrollSection(key: key, title: title, icon: icon, count: items.length, cell: (_, i) => _cell(items[i]));

  List<ScrollSection> _sections(List<Json> recent) {
    final server = store.servers.where((s) => s['id'] == store.serverId).firstOrNull;
    final icon = server?['icon_emoji'] as String?;
    Widget pic(IconData i) => Icon(i, size: 22, color: Palette.muted);
    return [
      if (recent.isNotEmpty) _section('recent', Pure.pickerWords['frequent'] as String, pic(Icons.schedule_rounded), recent),
      if (widget.customs && store.emoji.isNotEmpty)
        _section('server', server?['name'] as String? ?? Pure.chat('emoji', 'server'), icon != null ? EmojiGlyph(icon, store: store, size: 22) : pic(Icons.star_rounded), store.emoji),
      for (final c in store.emojiCategories) _section(c, Pure.emojiCategory(c), pic(_categoryIcons[c] ?? Icons.circle_outlined), store.catalogIn(c)),
    ];
  }

  Widget _cell(Json e) {
    final custom = e['t'] == 'custom';
    final sc = e['shortcode'] as String?;
    return Tooltip(
      message: custom
          ? ':${e['name']}:'
          : sc != null
              ? ':$sc:'
              : (e['name'] as String? ?? e['emoji'] as String),
      excludeFromSemantics: true,
      child: Semantics(button: true, label: custom ? Pure.spokenEmoji(e['name'] as String) : e['emoji'] as String, child: InkWell(
        borderRadius: BorderRadius.circular(8),
        onTap: () => widget.onPick(custom ? PickedEmoji.custom(e) : PickedEmoji.unicode(e['emoji'] as String)),
        child: Center(
          child: ExcludeSemantics(child: custom ? PackImage.segment(store, e, 32) : TwemojiImage(files: e['files'] as List?, size: 32, text: e['emoji'] as String)),
        ),
      )),
    );
  }

  @override
  Widget build(BuildContext context) {
    final searching = widget.query.trim().replaceAll(':', '').isNotEmpty;
    // The last answer while the next is on its way; nothing before the first.
    if (searching && found.isEmpty) return foundFor != widget.query ? const SizedBox.shrink() : _note(Pure.pickerWords['no_emoji'] as String);
    return SectionScroll(
      key: ValueKey(searching),
      sections: searching ? [_section('results', Pure.pickerWords['results'] as String, null, found)] : _all,
      target: 44,
      least: 6,
      place: searching ? null : widget.place,
    );
  }
}

// ---------------------------------------------------------------- stickers

/// Every pack in one scroll, what was sent last first; or what [query]
/// finds. A tap picks; a hold shows it big, and sliding shows the others.
class StickerChoice extends StatefulWidget {
  const StickerChoice({super.key, required this.store, required this.query, required this.onPick, this.place});
  final GuildStore store;
  final String query;
  final String? place;
  final void Function(Json sticker) onPick;

  /// The last sections by server, so the panel opens on them at once
  /// while the core is asked again.
  static final _cache = <String, List<Json>>{};

  /// Those showing now, to read again after packs change.
  static final _open = <_StickerChoiceState>{};

  /// A pack went in or out.
  static void changed() {
    _cache.clear();
    for (final s in _open) {
      s._reload();
    }
  }

  static Future<void> manage(BuildContext context, GuildStore store) async {
    await Navigator.of(context).push(MaterialPageRoute<void>(builder: (_) => StickerManagePage(store: store)));
    changed();
  }

  @override
  State<StickerChoice> createState() => _StickerChoiceState();
}

class _StickerChoiceState extends State<StickerChoice> {
  GuildStore get store => widget.store;
  late List<Json>? sections = StickerChoice._cache[store.serverId ?? ''];
  final _failed = <String>{};
  List<ScrollSection> _shown = const [];
  List<Json>? found;
  Timer? _soon;
  int _seq = 0, _load = 0;

  @override
  void initState() {
    super.initState();
    StickerChoice._open.add(this);
    _shown = _build();
    _reload();
    if (widget.query.isNotEmpty) _search();
  }

  @override
  void didUpdateWidget(StickerChoice oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.query != widget.query) _search();
  }

  @override
  void dispose() {
    StickerChoice._open.remove(this);
    _soon?.cancel();
    super.dispose();
  }

  void _show(List<Json> s) {
    StickerChoice._cache[store.serverId ?? ''] = s;
    sections = s;
    if (mounted) setState(() => _shown = _build());
  }

  Future<void> _reload() async {
    final load = ++_load;
    List<Json> s;
    try {
      s = ((await store.guild.call('sticker_sections', {if (!store.isHome && store.serverId != null) 'server': store.serverId}) as List?) ?? const []).cast<Json>();
    } catch (_) {
      if (mounted && sections == null) _show(const []);
      return;
    }
    if (!mounted || load != _load) return;
    _show(s);
    // Packs never read here, from the top: each fills its own place.
    for (final p in s.where((p) => p['stickers'] == null)) {
      await _read(p);
      if (!mounted || load != _load) return;
    }
  }

  Future<void> _read(Json p) async {
    final ref = p['pack'] as Json;
    final info = await store.stickerPack(ref['pack_id'] as String, ref['pack_key'] as String);
    if (!mounted) return;
    if (info == null) {
      setState(() {
        _failed.add(p['key'] as String);
        _shown = _build();
      });
      return;
    }
    _failed.remove(p['key']);
    final list = [for (final s in ((info['stickers'] as List?) ?? const []).cast<Json>()) {'pack': ref, 'sticker_id': s['id'], 'emoji': s['emoji']}];
    _show([for (final q in sections ?? const <Json>[]) q['key'] == p['key'] ? {...q, 'stickers': list} : q]);
  }

  void _search() {
    _soon?.cancel();
    final q = widget.query.trim();
    final seq = ++_seq;
    if (q.isEmpty) {
      found = null;
      return;
    }
    _soon = Timer(const Duration(milliseconds: 120), () async {
      try {
        final r = ((await store.guild.call('search_stickers', {'query': q, if (!store.isHome && store.serverId != null) 'server': store.serverId}) as List?) ?? const [])
            .cast<Json>();
        if (mounted && seq == _seq) setState(() => found = r);
      } catch (_) {}
    });
  }

  List<ScrollSection> _build() => [
        for (final p in sections ?? const <Json>[])
          () {
            final stickers = (p['stickers'] as List?)?.cast<Json>();
            final pack = p['pack'] as Json?;
            final key = p['key'] as String;
            return ScrollSection(
              key: key,
              title: p['title'] as String,
              icon: pack == null
                  ? Icon(Icons.schedule_rounded, size: 22, color: Palette.muted)
                  : PanelImage(store: store, packId: pack['pack_id'] as String, packKey: pack['pack_key'] as String, stickerId: (p['cover'] as int?) ?? 0, size: 28, still: true),
              count: stickers?.length ?? 0,
              cell: stickers == null ? null : (context, i) => _cell(stickerSeg(stickers[i])),
              state: stickers != null
                  ? SectionState.ready
                  : _failed.contains(key)
                      ? SectionState.failed
                      : SectionState.loading,
              onRetry: () {
                setState(() {
                  _failed.remove(key);
                  _shown = _build();
                });
                _read(p);
              },
            );
          }(),
      ];

  Widget _cell(Json st) => HoldCell(
        sticker: st,
        // Spoken: as its picture, inside.
        child: InkWell(
          key: ValueKey('sticker ${st['pack_id']} ${st['sticker_id']}'),
          borderRadius: BorderRadius.circular(10),
          onTap: () {
            HapticFeedback.selectionClick();
            widget.onPick(st);
          },
          child: Semantics(
            button: true,
            label: Pure.chatLine('sticker', {'emoji': st['fallback'] ?? ''}),
            excludeSemantics: true,
            child: LayoutBuilder(
              builder: (context, c) => Center(
                child: PanelImage(
                  store: store,
                  packId: st['pack_id'] as String,
                  packKey: st['pack_key'] as String,
                  stickerId: st['sticker_id'] as int,
                  size: (c.maxWidth - 8).floorToDouble(),
                  fallback: st['fallback'] as String?,
                ),
              ),
            ),
          ),
        ),
      );

  Widget _held(Widget scroll) => StickerHold(
        store: store,
        caption: (st) => (sections ?? const <Json>[]).where((p) => (p['pack'] as Json?)?['pack_id'] == st['pack_id']).firstOrNull?['title'] as String?,
        child: scroll,
      );

  @override
  Widget build(BuildContext context) {
    final w = Pure.pickerWords;
    if (widget.query.trim().isNotEmpty) {
      final f = found;
      if (f == null) return const SizedBox.shrink();
      if (f.isEmpty) return _note(w['no_stickers'] as String);
      return SectionScroll(
        key: const ValueKey('found'),
        sections: [ScrollSection(key: 'results', title: w['results'] as String, count: f.length, cell: (context, i) => _cell(stickerSeg(f[i])))],
        target: 78,
        least: 4,
        wrap: _held,
      );
    }
    final s = sections;
    if (s == null) return const SizedBox.shrink();
    if (s.isEmpty) return _none(w);
    final tiles = _tilesHeight(context) + 24;
    return SectionScroll(
      key: const ValueKey('packs'),
      sections: _shown,
      target: 78,
      least: 4,
      place: widget.place,
      retryLabel: w['pack_failed'] as String,
      wrap: _held,
      footerHeight: tiles,
      footer: Padding(padding: const EdgeInsets.fromLTRB(6, 12, 6, 12), child: _tiles(w)),
    );
  }

  /// Room for two lines of their words.
  static double _tilesHeight(BuildContext context) => MediaQuery.textScalerOf(context).scale(14) * 2.4 + 6;

  Widget _tiles(Map<String, dynamic> w) {
    Widget tile(Key key, IconData icon, String label, VoidCallback onTap) => Expanded(
          child: Material(
            color: Palette.input,
            borderRadius: BorderRadius.circular(10),
            clipBehavior: Clip.antiAlias,
            child: Semantics(button: true, child: InkWell(
              key: key,
              onTap: onTap,
              child: Center(
                child: Row(mainAxisSize: MainAxisSize.min, children: [
                  Icon(icon, size: 20, color: Palette.text),
                  const SizedBox(width: 6),
                  Flexible(
                    child: Text(label,
                        maxLines: 2, overflow: TextOverflow.ellipsis, style: TextStyle(height: 1.2, fontWeight: FontWeight.w600, color: Palette.text)),
                  ),
                ]),
              ),
            )),
          ),
        );
    return Row(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      tile(const ValueKey('add-pack'), Icons.add_rounded, w['add_pack'] as String, () => StickerChoice.manage(context, store)),
      const SizedBox(width: 8),
      tile(const ValueKey('make-sticker'), Icons.add_photo_alternate_outlined, w['make_sticker'] as String, () async {
        await showStickerMaker(context, store);
        StickerChoice.changed();
      }),
    ]);
  }

  Widget _none(Map<String, dynamic> w) => Center(
        child: SingleChildScrollView(
          padding: const EdgeInsets.all(20),
          child: Column(mainAxisSize: MainAxisSize.min, children: [
            Text(w['none_yet'] as String, style: TextStyle(fontWeight: FontWeight.w700, color: Palette.header)),
            const SizedBox(height: 4),
            Text(w['none_yet_note'] as String, textAlign: TextAlign.center, style: TextStyle(color: Palette.muted)),
            const SizedBox(height: 14),
            SizedBox(height: math.max(48, _tilesHeight(context)), child: _tiles(w)),
          ]),
        ),
      );
}
