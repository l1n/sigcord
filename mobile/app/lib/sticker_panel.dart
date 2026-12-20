// The sticker picker, a sticker in the chat (a tap opens its pack,
// sticker_pack.dart), and managing packs (see DESIGN.md, Stickers), as
// desktop's app/stickers.rs.
//
// The picker asks the core once for its shelf (the server's packs, then
// ours, with covers) and Recents, and loads a pack's stickers only when its
// page shows; each picture is fetched off the UI isolate and decoded at the
// size it's drawn (PackImage). One tap sends, through the outbox, so the
// sticker is in the chat at once; a hold shows it big, and sliding the
// finger shows the others it passes (sticker_hold.dart).

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'emoji.dart' show EmojiText;
import 'messages.dart' show PackImage;
import 'pure.dart';
import 'sticker_hold.dart';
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

/// The last shelf and Recents, so the picker opens on them at once while
/// the core is asked again (keyed by server).
final _shelfCache = <String, (List<Json>, List<Json>)>{};

/// After a pack goes in or out: the next picker asks again.
void forgetStickerShelf() => _shelfCache.clear();

Future<(List<Json>, List<Json>)> _loadShelf(GuildStore store) async {
  final g = store.guild;
  final r = await Future.wait([
    g.call('sticker_shelf', {if (!store.isHome && store.serverId != null) 'server': store.serverId}),
    g.call('recent_stickers'),
  ]);
  final v = (((r[0] as List?) ?? const []).cast<Json>(), ((r[1] as List?) ?? const []).cast<Json>());
  _shelfCache[store.serverId ?? ''] = v;
  return v;
}

/// The emoji sheet's sticker tab: pack tabs (Recents first), a page per
/// pack, search by emoji or name, and Manage.
class StickerPanel extends StatefulWidget {
  const StickerPanel({super.key, required this.store, required this.onSend, this.query = ''});
  final GuildStore store;
  final void Function(Json sticker) onSend;

  /// The sheet's search field: non-empty searches stickers.
  final String query;
  @override
  State<StickerPanel> createState() => _StickerPanelState();
}

class _StickerPanelState extends State<StickerPanel> {
  GuildStore get store => widget.store;
  List<Json>? shelf;
  List<Json> recents = const [];
  final pages = PageController();
  final strip = ScrollController();
  int page = 0;
  List<Json>? found;
  Timer? _searching;
  String _asked = '';

  @override
  void initState() {
    super.initState();
    final cached = _shelfCache[store.serverId ?? ''];
    if (cached != null) {
      shelf = cached.$1;
      recents = cached.$2;
    }
    _reload();
    _search();
  }

  @override
  void didUpdateWidget(StickerPanel old) {
    super.didUpdateWidget(old);
    if (old.query != widget.query) _search();
  }

  @override
  void dispose() {
    _searching?.cancel();
    pages.dispose();
    strip.dispose();
    super.dispose();
  }

  Future<void> _reload() async {
    try {
      final (s, r) = await _loadShelf(store);
      if (mounted) {
        setState(() {
          shelf = s;
          recents = r;
        });
      }
    } catch (_) {
      if (mounted && shelf == null) setState(() => shelf = const []);
    }
  }

  void _search() {
    _searching?.cancel();
    final q = widget.query.trim();
    if (q.isEmpty) {
      found = null;
      return;
    }
    _searching = Timer(const Duration(milliseconds: 120), () async {
      _asked = q;
      try {
        final r = ((await store.guild.call('search_stickers', {
                  'query': q,
                  if (!store.isHome && store.serverId != null) 'server': store.serverId,
                }) as List?) ??
                const [])
            .cast<Json>();
        if (mounted && _asked == q) setState(() => found = r);
      } catch (_) {}
    });
  }

  /// Recents (if any), then every pack on the shelf.
  List<Object> get _tabs => [if (recents.isNotEmpty) 'recents', ...?shelf];

  void _go(int i) {
    setState(() => page = i);
    pages.jumpToPage(i);
  }

  Future<void> _manage() async {
    await Navigator.of(context).push(MaterialPageRoute<void>(builder: (_) => StickerManagePage(store: store)));
    await _reload();
  }

  @override
  Widget build(BuildContext context) {
    final q = widget.query.trim();
    final Widget body;
    if (q.isNotEmpty) {
      final f = found;
      body = f == null
          ? const SizedBox.shrink()
          : f.isEmpty
              ? _note('No stickers match that. Try an emoji, or a word like “heart”.')
              : _held(_grid([for (final s in f) stickerSeg(s)], header: 'RESULTS'));
    } else if (shelf == null) {
      body = const Center(child: SizedBox(width: 24, height: 24, child: CircularProgressIndicator(strokeWidth: 2.5)));
    } else if (_tabs.isEmpty) {
      body = _empty();
    } else {
      final tabs = _tabs;
      final at = page.clamp(0, tabs.length - 1);
      body = Column(children: [
        _strip(tabs, at),
        Divider(height: 1, color: Palette.divider),
        Expanded(
          child: _held(PageView.builder(
            controller: pages,
            itemCount: tabs.length,
            onPageChanged: (i) => setState(() => page = i),
            itemBuilder: (context, i) => tabs[i] == 'recents'
                ? _grid([for (final s in recents) stickerSeg(s)], header: 'RECENT')
                : _PackPage(store: store, pack: tabs[i] as Json, cell: _cell),
          )),
        ),
      ]);
    }
    return body;
  }

  /// A hold on a sticker shows it big over the grid, with its pack's title.
  Widget _held(Widget grid) => StickerHold(
        store: store,
        caption: (st) => (shelf ?? const <Json>[]).where((p) => (p['pack'] as Json)['pack_id'] == st['pack_id']).firstOrNull?['title'] as String?,
        child: grid,
      );

  Widget _strip(List<Object> tabs, int at) {
    Widget cell(int i, String tip, Widget child) => Tooltip(
          message: tip,
          child: InkWell(
            borderRadius: BorderRadius.circular(8),
            onTap: () => _go(i),
            child: Container(
              width: 40,
              height: 40,
              margin: const EdgeInsets.symmetric(horizontal: 2),
              alignment: Alignment.center,
              decoration: BoxDecoration(color: i == at ? Palette.hoverStrong : null, borderRadius: BorderRadius.circular(8)),
              child: child,
            ),
          ),
        );
    return SizedBox(
      height: 48,
      child: Row(children: [
        Expanded(
          child: ListView(controller: strip, scrollDirection: Axis.horizontal, padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 4), children: [
            for (var i = 0; i < tabs.length; i++) ...[
              if (i > 0 && tabs[i] is Json && tabs[i - 1] is Json && (tabs[i] as Json)['source'] == 'mine' && (tabs[i - 1] as Json)['source'] == 'server')
                Container(width: 1, margin: const EdgeInsets.symmetric(horizontal: 4, vertical: 8), color: Palette.divider),
              if (tabs[i] == 'recents')
                cell(i, 'Recent', Icon(Icons.schedule_rounded, size: 22, color: Palette.muted))
              else
                cell(
                  i,
                  (tabs[i] as Json)['source'] == 'server' ? '${(tabs[i] as Json)['title']} (this server’s)' : '${(tabs[i] as Json)['title']}',
                  _cover(tabs[i] as Json),
                ),
            ],
          ]),
        ),
        IconButton(tooltip: 'Manage sticker packs', icon: Icon(Icons.settings_outlined, color: Palette.muted), onPressed: _manage),
      ]),
    );
  }

  Widget _cover(Json p) {
    final pack = p['pack'] as Json;
    return PackImage(store: store, packId: pack['pack_id'] as String, packKey: pack['pack_key'] as String, stickerId: (p['cover'] as int?) ?? 0, size: 28);
  }

  Widget _cell(Json st) => HoldCell(
        sticker: st,
        child: GestureDetector(
          key: ValueKey('sticker ${st['pack_id']} ${st['sticker_id']}'),
          behavior: HitTestBehavior.opaque,
          onTap: () => widget.onSend(st),
          child: Semantics(
            button: true,
            label: 'Sticker ${st['fallback'] ?? ''}',
            child: Center(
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
        ),
      );

  Widget _grid(List<Json> stickers, {required String header}) => _stickerGrid(header, stickers, _cell);

  Widget _note(String text) => Center(
        child: Padding(padding: const EdgeInsets.all(24), child: Text(text, textAlign: TextAlign.center, style: TextStyle(color: Palette.muted))),
      );

  Widget _empty() => Center(
        child: Padding(
          padding: const EdgeInsets.all(24),
          child: Column(mainAxisSize: MainAxisSize.min, children: [
            Icon(Icons.sticky_note_2_outlined, size: 44, color: Palette.faint),
            const SizedBox(height: 10),
            Text('No stickers yet', style: TextStyle(fontWeight: FontWeight.w700, color: Palette.header)),
            const SizedBox(height: 6),
            Text(
              'Sticker packs you install in Signal show here, from your phone. Tap a sticker someone sent to add its pack, or add one by its link.',
              textAlign: TextAlign.center,
              style: TextStyle(color: Palette.muted),
            ),
            const SizedBox(height: 12),
            OutlinedButton.icon(onPressed: _manage, icon: const Icon(Icons.add_link_rounded), label: const Text('Add a pack')),
          ]),
        ),
      );
}

Widget _stickerGrid(String header, List<Json> stickers, Widget Function(Json) cell) => CustomScrollView(slivers: [
      SliverToBoxAdapter(
        child: Padding(
          padding: const EdgeInsets.fromLTRB(14, 10, 14, 6),
          child: Text(header, maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
        ),
      ),
      SliverPadding(
        padding: const EdgeInsets.symmetric(horizontal: 8),
        // Built as they scroll in: only what shows fetches and decodes.
        sliver: SliverGrid.builder(
          gridDelegate: const SliverGridDelegateWithMaxCrossAxisExtent(maxCrossAxisExtent: 84),
          itemCount: stickers.length,
          itemBuilder: (context, i) => cell(stickers[i]),
        ),
      ),
      const SliverToBoxAdapter(child: SizedBox(height: 12)),
    ]);

/// One pack's page: its stickers, asked for when the page first shows.
class _PackPage extends StatelessWidget {
  const _PackPage({required this.store, required this.pack, required this.cell});
  final GuildStore store;
  final Json pack;
  final Widget Function(Json) cell;

  @override
  Widget build(BuildContext context) {
    final ref = pack['pack'] as Json;
    return FutureBuilder<Json?>(
      future: store.stickerPack(ref['pack_id'] as String, ref['pack_key'] as String),
      builder: (context, snap) {
        if (snap.connectionState != ConnectionState.done) return const SizedBox.shrink();
        final info = snap.data;
        if (info == null) {
          return Center(
            child: Text('Couldn’t load this pack. Check your connection; it tries again next time.',
                textAlign: TextAlign.center, style: TextStyle(color: Palette.muted)),
          );
        }
        final given = (info['title'] as String? ?? '').trim();
        final title = (given.isEmpty ? pack['title'] as String? ?? 'Stickers' : given).toUpperCase();
        final author = (info['author'] as String? ?? '').trim();
        final stickers = [for (final s in ((info['stickers'] as List?) ?? const []).cast<Json>()) _seg(ref, s['id'] as int, s['emoji'] as String?)];
        if (stickers.isEmpty) return Center(child: Text('This pack is empty.', style: TextStyle(color: Palette.muted)));
        return _stickerGrid(author.isEmpty ? title : '$title · BY ${author.toUpperCase()}', stickers, cell);
      },
    );
  }
}

/// A sticker in the chat: no bubble, [chatStickerSize], playing; a tap
/// opens its pack with it marked (sticker_pack.dart), as Signal's does. A
/// long press is the message's menu, as on any message.
class ChatSticker extends StatelessWidget {
  const ChatSticker({super.key, required this.store, required this.sticker});
  final GuildStore store;

  /// The message's `sticker`: {pack: {pack_id, pack_key}, sticker_id, emoji}.
  final Json sticker;

  @override
  Widget build(BuildContext context) {
    final pack = sticker['pack'] as Json;
    return GestureDetector(
      key: const ValueKey('sticker'),
      onTap: () => showStickerPack(context, store, pack, marked: sticker['sticker_id'] as int?),
      child: Semantics(
        image: true,
        label: 'Sticker ${sticker['emoji'] ?? ''}',
        child: PackImage(
          store: store,
          packId: pack['pack_id'] as String,
          packKey: pack['pack_key'] as String,
          stickerId: sticker['sticker_id'] as int,
          size: chatStickerSize,
          fallback: sticker['emoji'] as String?,
        ),
      ),
    );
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
    shelf = _shelfCache[store.serverId ?? '']?.$1;
    _load();
  }

  @override
  void dispose() {
    link.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    try {
      final (s, _) = await _loadShelf(store);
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
        title: EmojiText(p['title'] as String? ?? 'Stickers', store: store, maxLines: 1),
        subtitle: Text(subtitle),
        trailing: editable
            ? Row(mainAxisSize: MainAxisSize.min, children: [
                IconButton(tooltip: 'Move up', icon: const Icon(Icons.arrow_upward_rounded), onPressed: i > 0 ? () => _move(p, -1) : null),
                IconButton(
                    tooltip: 'Move down', icon: const Icon(Icons.arrow_downward_rounded), onPressed: i < list.length - 1 ? () => _move(p, 1) : null),
                IconButton(tooltip: 'Remove', icon: Icon(Icons.delete_outline_rounded, color: Palette.danger), onPressed: () => _remove(p)),
              ])
            : null,
      );
    }

    return Scaffold(
      backgroundColor: Palette.chat,
      appBar: AppBar(title: const Text('Sticker packs'), backgroundColor: Palette.sidebar),
      body: ListView(children: [
        // Making our own (sticker_maker.dart).
        ListTile(
          key: const ValueKey('create sticker pack'),
          leading: Icon(Icons.add_photo_alternate_outlined, color: Palette.accent),
          title: const Text('Create sticker pack'),
          onTap: () => showStickerMaker(context, store),
        ),
        if (!store.isHome && server.isNotEmpty) ...[
          head('THIS SERVER’S'),
          for (final p in server)
            _holdsEmoji(p)
                ? row(p, server, editable: false, subtitle: 'Holds this server’s emoji')
                : row(p, added, editable: admin, subtitle: 'Added for everyone here'),
        ],
        head('YOURS, IN EVERY CHAT'),
        if (mine.isEmpty)
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 6),
            child: Text('No sticker packs yet.', style: TextStyle(color: Palette.muted)),
          ),
        for (final p in mine) row(p, mine, editable: true, subtitle: 'Installed in your Signal'),
        head('ADD A PACK BY ITS LINK'),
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
            FilledButton(onPressed: _openLink, child: const Text('Open')),
          ]),
        ),
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 6, 16, 24),
          child: Text('Opens the pack. Add puts it in your Signal’s stickers, on all your devices.', style: TextStyle(fontSize: 12.5, color: Palette.muted)),
        ),
      ]),
    );
  }
}
