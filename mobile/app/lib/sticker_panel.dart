// A sticker in the chat (a tap opens its pack, sticker_pack.dart), and
// managing packs (see DESIGN.md, Stickers), as desktop's app/stickers.rs.
// Choosing one is the expression panel's (expressions.dart).

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'emoji.dart' show EmojiText;
import 'messages.dart' show PackImage;
import 'panel_dock.dart' show StickersOpen;
import 'pure.dart';
import 'sticker_maker.dart' show showStickerMaker;
import 'sticker_pack.dart' show showStickerPack;
import 'stickers.dart' show addedPacks;
import 'store.dart';
import 'theme.dart';

/// The size a sticker is drawn in the chat (Discord's 160).
const chatStickerSize = 160.0;

/// A sticker as the picker and `sendSticker` take it.
Json _seg(Json pack, int id, String? emoji) =>
    {'pack_id': pack['pack_id'], 'pack_key': pack['pack_key'], 'sticker_id': id, 'fallback': emoji ?? ''};

/// From `recent_stickers` / `search_stickers` / a message's `sticker`.
Json stickerSeg(Json s) => _seg(s['pack'] as Json, s['sticker_id'] as int, s['emoji'] as String?);

/// A sticker in the chat: no bubble, [chatStickerSize], playing (but while
/// the panel under the chat shows stickers, so what moves is what's being
/// chosen from); a tap opens its pack with it marked (sticker_pack.dart), as Signal's does. A
/// long press is the message's menu, as on any message.
class ChatSticker extends StatelessWidget {
  const ChatSticker({super.key, required this.store, required this.sticker});
  final GuildStore store;

  /// The message's `sticker`: {pack: {pack_id, pack_key}, sticker_id, emoji}.
  final Json sticker;

  @override
  Widget build(BuildContext context) {
    final pack = sticker['pack'] as Json;
    return Semantics(button: true, child: GestureDetector(
      key: const ValueKey('sticker'),
      onTap: () => showStickerPack(context, store, pack, marked: sticker['sticker_id'] as int?),
      child: Semantics(
        image: true,
        label: Pure.chatLine('sticker', {'emoji': sticker['emoji'] ?? ''}),
        child: TickerMode(
          enabled: !StickersOpen.of(context),
          child: PackImage(
            store: store,
            packId: pack['pack_id'] as String,
            packKey: pack['pack_key'] as String,
            stickerId: sticker['sticker_id'] as int,
            size: chatStickerSize,
            fallback: sticker['emoji'] as String?,
          ),
        ),
      ),
    ));
  }
}

/// Manage sticker packs: this server's (admins reorder and remove the
/// ones added), ours (reorder, remove), and adding one by its link.
class StickerManagePage extends StatefulWidget {
  const StickerManagePage({super.key, required this.store});
  final GuildStore store;
  @override
  State<StickerManagePage> createState() => _StickerManagePageState();
}

class _StickerManagePageState extends State<StickerManagePage> {
  GuildStore get store => widget.store;
  List<Json>? shelf;
  final link = TextEditingController();

  @override
  void initState() {
    super.initState();
    _load();
  }

  @override
  void dispose() {
    link.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    try {
      final s = ((await store.guild.call('sticker_shelf', {if (!store.isHome && store.serverId != null) 'server': store.serverId}) as List?) ?? const []).cast<Json>();
      if (mounted) setState(() => shelf = s);
    } catch (_) {}
  }

  Future<void> _act(Future<dynamic> Function() f) async {
    await store.run(f);
    await _load();
  }

  /// The server's emoji live in this pack: it stays, first.
  bool _holdsEmoji(Json p) => p['source'] == 'server' && store.emoji.any((e) => e['pack_id'] == (p['pack'] as Json)['pack_id']);

  /// One place up (-1) or down (1) among its own kind.
  Future<void> _move(Json p, int by) async {
    final source = p['source'];
    final ids = [
      for (final q in shelf ?? const <Json>[])
        if (q['source'] == source && !_holdsEmoji(q)) (q['pack'] as Json)['pack_id'] as String
    ];
    final id = (p['pack'] as Json)['pack_id'] as String;
    final i = ids.indexOf(id), j = (ids.indexOf(id) + by).clamp(0, ids.length - 1);
    if (i < 0 || i == j) return;
    if (source == 'mine') {
      ids[i] = ids[j];
      ids[j] = id;
      await _act(() => store.guild.call('set_sticker_order', {'packs': ids}));
    } else {
      // The server's list may hold packs the shelf doesn't show.
      final to = (await addedPacks(store)).indexWhere((a) => a['pack_id'] == ids[j]);
      if (to >= 0) await _act(() => store.guild.call('move_sticker_pack', {'server': store.serverId, 'pack_id': id, 'to': to}));
    }
  }

  Future<void> _remove(Json p) async {
    final ref = p['pack'] as Json;
    if (p['source'] == 'mine') {
      await _act(() => store.guild.call('install_sticker_pack', {'pack_id': ref['pack_id'], 'pack_key': ref['pack_key'], 'install': false}));
    } else {
      await _act(() => store.guild.call('remove_sticker_pack', {'server': store.serverId, 'pack_id': ref['pack_id']}));
    }
  }

  /// A pasted pack link opens the pack, as a tap on one of its stickers
  /// does: Add is there.
  Future<void> _openLink() async {
    final p = Pure.stickerLink(link.text);
    if (p == null) {
      store.showNotice('That isn’t a Signal sticker pack link (https://signal.art/addstickers/#pack_id=…&pack_key=…).');
      return;
    }
    link.clear();
    await showStickerPack(context, store, {'pack_id': p.packId, 'pack_key': p.packKey});
    await _load();
  }

  @override
  Widget build(BuildContext context) {
    final all = shelf ?? const <Json>[];
    final server = [for (final p in all) if (p['source'] == 'server') p];
    final added = [for (final p in server) if (!_holdsEmoji(p)) p];
    final mine = [for (final p in all) if (p['source'] == 'mine') p];
    final admin = store.can('manage_emoji');
    Widget head(String t) => Padding(
          padding: const EdgeInsets.fromLTRB(16, 16, 16, 4),
          child: Text(t, style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
        );
    Widget row(Json p, List<Json> list, {required bool editable, required String subtitle}) {
      final ref = p['pack'] as Json;
      final i = list.indexOf(p);
      return ListTile(
        key: ValueKey('manage ${ref['pack_id']}'),
        leading: PackImage(store: store, packId: ref['pack_id'] as String, packKey: ref['pack_key'] as String, stickerId: (p['cover'] as int?) ?? 0, size: 36),
        title: EmojiText(p['title'] as String? ?? Pure.chat('stickers', 'untitled'), store: store, maxLines: 1),
        subtitle: Text(subtitle),
        trailing: editable
            ? Row(mainAxisSize: MainAxisSize.min, children: [
                IconButton(tooltip: Pure.chat('stickers', 'move_up'), icon: const Icon(Icons.arrow_upward_rounded), onPressed: i > 0 ? () => _move(p, -1) : null),
                IconButton(
                    tooltip: Pure.chat('stickers', 'move_down'), icon: const Icon(Icons.arrow_downward_rounded), onPressed: i < list.length - 1 ? () => _move(p, 1) : null),
                IconButton(tooltip: Pure.chat('stickers', 'remove'), icon: Icon(Icons.delete_outline_rounded, color: Palette.danger), onPressed: () => _remove(p)),
              ])
            : null,
      );
    }

    return Scaffold(
      backgroundColor: Palette.chat,
      appBar: AppBar(title: Text(Pure.chat('stickers', 'title')), backgroundColor: Palette.sidebar),
      body: ListView(children: [
        // Making our own (sticker_maker.dart).
        ListTile(
          key: const ValueKey('create sticker pack'),
          leading: Icon(Icons.add_photo_alternate_outlined, color: Palette.accent),
          title: Text(Pure.chat('stickers', 'create')),
          onTap: () => showStickerMaker(context, store),
        ),
        if (!store.isHome && server.isNotEmpty) ...[
          head(Pure.chat('stickers', 'this_servers')),
          for (final p in server)
            _holdsEmoji(p)
                ? row(p, server, editable: false, subtitle: Pure.chat('stickers', 'holds_emoji'))
                : row(p, added, editable: admin, subtitle: Pure.chat('stickers', 'for_everyone')),
        ],
        head(Pure.chat('stickers', 'yours')),
        if (mine.isEmpty)
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 6),
            child: Text(Pure.chat('stickers', 'none'), style: TextStyle(color: Palette.muted)),
          ),
        for (final p in mine) row(p, mine, editable: true, subtitle: Pure.chat('stickers', 'installed')),
        head(Pure.chat('stickers', 'by_link')),
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 16),
          child: Row(children: [
            Expanded(
              child: TextField(
                controller: link,
                autocorrect: false,
                decoration: const InputDecoration(isDense: true, hintText: 'https://signal.art/addstickers/#pack_id=…'),
                onSubmitted: (_) => _openLink(),
              ),
            ),
            const SizedBox(width: 8),
            FilledButton(onPressed: _openLink, child: Text(Pure.chat('stickers', 'open'))),
          ]),
        ),
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 6, 16, 24),
          child: Text(Pure.chat('stickers', 'by_link_note'), style: TextStyle(fontSize: 12.5, color: Palette.muted)),
        ),
      ]),
    );
  }
}
