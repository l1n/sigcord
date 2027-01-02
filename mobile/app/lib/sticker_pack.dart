// A sticker pack, as Signal's pack preview shows it (see DESIGN.md,
// Stickers, The pack view): its title and author, all its stickers with
// the one tapped marked and scrolled to, Add or Remove, Add to <server>
// for those who manage emoji, and its link to copy or share. What it shows
// and offers is asked of core (sticker_pack_view), and each button is one
// of its actions (sticker_pack_act); this draws it. A tap on a sticker in
// a message opens it, and so does a pack link in Manage sticker packs. The
// desktop draws the same view (apps/desktop/src/app/stickers.rs).

import 'dart:async';
import 'dart:math' as math;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'attachments.dart' show NativeFiles;
import 'copied.dart';
import 'copy_ids.dart' show copyItems;
import 'emoji.dart' show EmojiText;
import 'messages.dart' show PackImage;
import 'native.dart' show NativeError;
import 'sticker_hold.dart';
import 'expressions.dart' show StickerChoice;
import 'sticker_panel.dart' show stickerSeg;
import 'store.dart';
import 'theme.dart';
import 'pure.dart';

/// A picker cell's width, as the picker's grid.
const _cellExtent = 84.0;

/// Open [pack] ({pack_id, pack_key}), with the sticker [marked] marked.
/// Done once it's closed and what its button asked is done, so Manage
/// lists a pack just added. [here]: false for a pack the sticker maker
/// just published, which has its own list to add it to servers.
Future<void> showStickerPack(BuildContext context, GuildStore store, Json pack, {int? marked, bool here = true}) async {
  final acting = await showModalBottomSheet<Future<void>>(
    context: context,
    isScrollControlled: true,
    builder: (_) => StickerPackSheet(store: store, pack: pack, marked: marked, here: here),
  );
  await acting;
}

class StickerPackSheet extends StatefulWidget {
  const StickerPackSheet({super.key, required this.store, required this.pack, this.marked, this.here = true});
  final GuildStore store;

  /// {pack_id, pack_key}.
  final Json pack;
  final int? marked;

  /// Seen in the open server, so it can be added to it.
  final bool here;
  @override
  State<StickerPackSheet> createState() => _StickerPackSheetState();
}

class _StickerPackSheetState extends State<StickerPackSheet> {
  GuildStore get store => widget.store;
  Json? view;
  String? failed;
  ScrollController? grid;
  bool copied = false;
  Timer? _copiedTimer;

  /// Developer Mode's id, beside Copy link (copy_ids.dart).
  List<Json> _ids = const [];

  Map<String, dynamic> get _ask => {
        'pack_id': widget.pack['pack_id'],
        'pack_key': widget.pack['pack_key'],
        if (widget.here && !store.isHome && store.serverId != null) 'server': store.serverId,
      };

  @override
  void initState() {
    super.initState();
    _load();
    copyItems(store, {'kind': 'sticker_pack', 'pack_id': widget.pack['pack_id']}).then((ids) {
      if (mounted) setState(() => _ids = ids);
    });
  }

  @override
  void dispose() {
    _copiedTimer?.cancel();
    grid?.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    if (view != null || failed != null) {
      setState(() {
        view = null;
        failed = null;
      });
    }
    try {
      final v = await store.guild.call('sticker_pack_view', {..._ask, if (widget.marked != null) 'sticker_id': widget.marked}) as Json?;
      if (mounted) setState(() => view = v);
    } on NativeError catch (e) {
      if (mounted) setState(() => failed = e.text ?? e.toString());
    } catch (e) {
      if (mounted) setState(() => failed = e.toString());
    }
  }

  /// One of the view's buttons: done behind, the sheet closed, and the
  /// words for it shown.
  void _act(Json button) {
    Navigator.pop(
        context,
        store.run(() async {
          final words = await store.guild.call('sticker_pack_act', {..._ask, 'action': button['action']});
          StickerChoice.changed();
          if (words is String) store.showNotice(words);
        }));
  }

  // "Copied" on the button where the system doesn't say it (copied.dart).
  Future<void> _copy(String link) => copyText(link, Pure.chat('stickers', 'copied'), (_) {
        if (!mounted) return;
        _copiedTimer?.cancel();
        setState(() => copied = true);
        _copiedTimer = Timer(const Duration(seconds: 2), () {
          if (mounted) setState(() => copied = false);
        });
      }, what: Copying.link);

  @override
  Widget build(BuildContext context) {
    final v = view;
    return SafeArea(
      child: ConstrainedBox(
        constraints: BoxConstraints(maxHeight: MediaQuery.sizeOf(context).height * 0.85),
        // A held sticker shows big over the whole sheet, not just its
        // grid, which may be a single row.
        child: StickerHold(
          store: store,
          caption: (_) => v?['title'] as String?,
          child: Column(
            key: const ValueKey('sticker-pack'),
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              _head(v),
              Divider(height: 1, color: Palette.divider),
              if (v == null && failed == null)
                const Padding(
                  padding: EdgeInsets.all(32),
                  child: Center(child: SizedBox(width: 24, height: 24, child: CircularProgressIndicator(strokeWidth: 2.5))),
                )
              else if (v == null || v['error'] != null)
                _trouble(v?['error'] as String? ?? failed ?? '')
              else
                Flexible(child: _grid(v)),
              if (v != null) _buttons(v),
            ],
          ),
        ),
      ),
    );
  }

  Widget _head(Json? v) {
    final pack = widget.pack;
    final cover = (v?['cover'] as int?) ?? widget.marked;
    final link = v?['link'] as String?;
    return Padding(
      padding: const EdgeInsets.fromLTRB(16, 16, 8, 12),
      child: Row(children: [
        if (cover != null)
          PackImage(store: store, packId: pack['pack_id'] as String, packKey: pack['pack_key'] as String, stickerId: cover, size: 64)
        else
          const SizedBox(width: 64, height: 64),
        const SizedBox(width: 14),
        Expanded(
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
            if (v != null)
              EmojiText(v['title'] as String? ?? '', store: store, maxLines: 2, style: TextStyle(fontSize: 18, fontWeight: FontWeight.w800, color: Palette.header)),
            if ((v?['summary'] as String? ?? '').isNotEmpty) ...[
              const SizedBox(height: 2),
              EmojiText(v!['summary'] as String, store: store, maxLines: 1, style: TextStyle(color: Palette.muted)),
            ],
          ]),
        ),
        if (link != null) IconButton(tooltip: Pure.chat('stickers', 'share'), icon: Icon(Icons.share_outlined, color: Palette.muted), onPressed: () => NativeFiles.shareText(link)),
      ]),
    );
  }

  Widget _trouble(String why) => Padding(
        padding: const EdgeInsets.fromLTRB(24, 24, 24, 8),
        child: Column(mainAxisSize: MainAxisSize.min, children: [
          Text(why, textAlign: TextAlign.center, style: TextStyle(color: Palette.muted)),
          const SizedBox(height: 10),
          OutlinedButton(onPressed: _load, child: Text(Pure.chat('stickers', 'try_again'))),
        ]),
      );

  Widget _grid(Json v) {
    final stickers = [for (final s in ((v['stickers'] as List?) ?? const []).cast<Json>()) stickerSeg(s)];
    final marked = v['marked'] as int?;
    return LayoutBuilder(builder: (context, c) {
      // The marked one's row in view, with the row above it: the grid
      // lays out as SliverGridDelegateWithMaxCrossAxisExtent does.
      final across = math.max(1, ((c.maxWidth - 16) / _cellExtent).ceil());
      final row = (c.maxWidth - 16) / across;
      grid ??= ScrollController(initialScrollOffset: marked == null ? 0 : math.max(0, (marked ~/ across - 1) * row));
      return GridView.builder(
        controller: grid,
        shrinkWrap: true,
        padding: const EdgeInsets.fromLTRB(8, 8, 8, 8),
        gridDelegate: const SliverGridDelegateWithMaxCrossAxisExtent(maxCrossAxisExtent: _cellExtent),
        itemCount: stickers.length,
        itemBuilder: (context, i) => _cell(stickers[i], i == marked),
      );
    });
  }

  Widget _cell(Json st, bool on) => HoldCell(
        sticker: st,
        child: Container(
          key: ValueKey('pack sticker ${st['sticker_id']}'),
          margin: const EdgeInsets.all(3),
          alignment: Alignment.center,
          decoration: on
              ? BoxDecoration(color: Palette.hoverStrong, borderRadius: BorderRadius.circular(10), border: Border.all(color: Palette.accent, width: 2))
              : null,
          child: Semantics(
            image: true,
            selected: on,
            label: Pure.chatLine('sticker', {'emoji': st['fallback'] ?? ''}),
            child: PackImage(
              store: store,
              packId: st['pack_id'] as String,
              packKey: st['pack_key'] as String,
              stickerId: st['sticker_id'] as int,
              size: 64,
              fallback: st['fallback'] as String?,
            ),
          ),
        ),
      );

  Widget _buttons(Json v) {
    final link = v['link'] as String? ?? '';
    return Padding(
      padding: const EdgeInsets.fromLTRB(16, 8, 16, 12),
      child: Wrap(spacing: 8, runSpacing: 4, crossAxisAlignment: WrapCrossAlignment.center, children: [
        for (final a in ((v['actions'] as List?) ?? const []).cast<Json>())
          a['primary'] == true
              ? FilledButton(onPressed: () => _act(a), child: EmojiText(a['label'] as String? ?? '', store: store, maxLines: 1))
              : OutlinedButton(onPressed: () => _act(a), child: EmojiText(a['label'] as String? ?? '', store: store, maxLines: 1)),
        if (link.isNotEmpty)
          TextButton.icon(
            onPressed: () => _copy(link),
            icon: Icon(copied ? Icons.check_rounded : Icons.link_rounded, size: 18),
            label: Text(copied ? Pure.chat('stickers', 'copied') : Pure.chat('stickers', 'copy_link')),
          ),
        for (final i in _ids)
          TextButton.icon(
            key: ValueKey('copy-${i['key']}'),
            onPressed: () => copyOnly(i['text'] as String? ?? '', Copying.text),
            icon: const Icon(Icons.tag_rounded, size: 18),
            label: Text(i['label'] as String? ?? ''),
          ),
      ]),
    );
  }
}
