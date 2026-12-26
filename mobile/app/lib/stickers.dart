// Someone else's Signal sticker pack, added to a server's sticker picker
// from its link, in the server's emoji settings (as desktop does). A
// sticker someone sent opens its pack instead (sticker_pack.dart), where
// Add to <server> is too.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'messages.dart' show PackImage;
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

/// The packs added to a server (not its emoji pack): {pack_id, pack_key, title}.
Future<List<Json>> addedPacks(GuildStore store) async {
  try {
    final m = await store.guild.call('manifest', {'server': store.serverId}) as Json?;
    return [
      for (final p in ((m?['sticker_packs'] as List?) ?? []).cast<Json>()) {...(p['pack'] as Json), 'title': p['title']},
    ];
  } catch (_) {
    return [];
  }
}

/// `"Add this pack to <server>"`: a look at the pack, its title, and Add.
Future<void> showAddStickerPack(BuildContext context, GuildStore store, String packId, String packKey) async {
  final server = store.tree?['name'] as String? ?? 'this server';
  final info = await store.stickerPack(packId, packKey);
  if (!context.mounted) return;
  final stickers = ((info?['stickers'] as List?) ?? []).cast<Json>();
  final given = (info?['title'] as String? ?? '').trim();
  final author = (info?['author'] as String? ?? '').trim();
  final title = TextEditingController(text: given.isEmpty ? 'Stickers' : given);
  final ok = await showDialog<bool>(
    context: context,
    builder: (ctx) => AlertDialog(
      title: Text('Add this pack to $server?'),
      content: SingleChildScrollView(
        child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
          Text(
            [
              '${stickers.length} ${stickers.length == 1 ? 'sticker' : 'stickers'}',
              if (author.isNotEmpty) 'by $author',
            ].join(' '),
            style: TextStyle(color: Palette.muted),
          ),
          const SizedBox(height: 10),
          Wrap(spacing: 8, runSpacing: 8, children: [
            for (final s in stickers.take(12))
              Container(
                padding: const EdgeInsets.all(4),
                decoration: BoxDecoration(color: Palette.rail, borderRadius: BorderRadius.circular(8)),
                child: PackImage(
                    store: store, packId: packId, packKey: packKey, stickerId: s['id'] as int, size: 48, fallback: s['emoji'] as String?),
              ),
          ]),
          const SizedBox(height: 14),
          TextField(
            controller: title,
            maxLength: 100,
            decoration: const InputDecoration(labelText: 'Name in the sticker picker'),
            onSubmitted: (_) => Navigator.pop(ctx, true),
          ),
          Text('Everyone here gets it in their sticker picker. It stays the pack’s owner’s: they can’t be stopped from changing it.',
              style: TextStyle(fontSize: 12.5, color: Palette.muted)),
        ]),
      ),
      actions: [
        TextButton(onPressed: () => Navigator.pop(ctx, false), child: const Text('Cancel')),
        FilledButton(onPressed: () => Navigator.pop(ctx, true), child: const Text('Add pack')),
      ],
    ),
  );
  if (ok != true) return;
  await store.run(() async {
    await store.guild
        .call('add_sticker_pack', {'server': store.serverId, 'pack_id': packId, 'pack_key': packKey, 'title': title.text.trim()});
    store.showNotice('Added ${title.text.trim().isEmpty ? 'the pack' : title.text.trim()} to $server’s stickers.');
  });
}

/// The emoji manager's sticker packs: the added ones, and adding one by
/// its link.
class StickerPacksSection extends StatefulWidget {
  const StickerPacksSection({super.key, required this.store});
  final GuildStore store;
  @override
  State<StickerPacksSection> createState() => _StickerPacksSectionState();
}

class _StickerPacksSectionState extends State<StickerPacksSection> {
  List<Json>? packs;
  GuildStore get store => widget.store;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    final p = await addedPacks(store);
    if (mounted) setState(() => packs = p);
  }

  Future<void> _addByLink() async {
    final link = TextEditingController();
    final url = await showDialog<String>(
      context: context,
      builder: (ctx) => AlertDialog(
        scrollable: true,
        title: const Text('Add a sticker pack'),
        content: TextField(
          controller: link,
          autofocus: true,
          autocorrect: false,
          decoration: const InputDecoration(
            labelText: 'Pack link',
            hintText: 'https://signal.art/addstickers/#pack_id=…',
            helperText: 'From the pack’s share button in Signal, or signal.art',
          ),
          onSubmitted: (v) => Navigator.pop(ctx, v),
        ),
        actions: [
          TextButton(onPressed: () => Navigator.pop(ctx), child: const Text('Cancel')),
          FilledButton(onPressed: () => Navigator.pop(ctx, link.text), child: const Text('Next')),
        ],
      ),
    );
    if (url == null || !mounted) return;
    final p = Pure.stickerLink(url);
    if (p == null) {
      store.showNotice('That isn’t a Signal sticker pack link (https://signal.art/addstickers/#pack_id=…&pack_key=…).');
      return;
    }
    await showAddStickerPack(context, store, p.packId, p.packKey);
    await _load();
  }

  @override
  Widget build(BuildContext context) => Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 16, 16, 2),
          child: Text('STICKER PACKS', style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
        ),
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 0, 16, 4),
          child: Text('Packs added here show in everyone’s sticker picker.', style: TextStyle(fontSize: 12.5, color: Palette.muted)),
        ),
        for (final p in packs ?? const <Json>[])
          ListTile(
            dense: true,
            leading: PackImage(store: store, packId: p['pack_id'] as String, packKey: p['pack_key'] as String, stickerId: 0, size: 32),
            title: Text(p['title'] as String? ?? 'Stickers'),
            // As desktop: the pack behind the server's emoji, or one added.
            subtitle: Text('${store.emoji.any((e) => e['pack_id'] == p['pack_id']) ? 'Holds server emoji' : 'Sticker pack'}'
                ' · ${(p['pack_id'] as String).substring(0, 8)}…'),
          ),
        if (store.can('manage_emoji'))
          ListTile(
            leading: const Icon(Icons.add_link_rounded),
            title: const Text('Add a sticker pack link'),
            onTap: _addByLink,
          ),
      ]);
}
