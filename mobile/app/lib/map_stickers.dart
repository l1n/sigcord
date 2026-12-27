// Stickers on the friend map (guild_core::friend_map::stickers, whose
// words, sizes and places these are): how one looks, its card, and the
// sheet that puts one up at a spot or by a friend's pin.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'emoji.dart' show TwemojiImage;
import 'friend_map.dart' show MapSource, StoreMapSource;
import 'messages.dart' show PackImage;
import 'pure.dart';
import 'sticker_pack.dart' show showStickerPack;
import 'store.dart';
import 'theme.dart';

GuildStore? _storeOf(MapSource src) => switch (src) { StoreMapSource s => s.store, _ => null };

/// [s] is one on the map, or one of the shelf's: {emoji, files, sticker?}.
class MapStickerFace extends StatelessWidget {
  const MapStickerFace({super.key, required this.src, required this.s, required this.size});
  final MapSource src;
  final Json s;
  final double size;

  @override
  Widget build(BuildContext context) {
    final st = s['sticker'] as Map?;
    final store = _storeOf(src);
    if (st == null || store == null) return TwemojiImage(files: s['files'] as List?, size: size, text: s['emoji'] as String?);
    final pack = st['pack'] as Map;
    return PackImage(
        store: store,
        packId: pack['pack_id'] as String,
        packKey: pack['pack_key'] as String,
        stickerId: st['sticker_id'] as int,
        size: size,
        fallback: s['emoji'] as String?);
  }
}

/// Whose it is, for how long, and what can be done with it.
class MapStickerCard extends StatelessWidget {
  const MapStickerCard({super.key, required this.src, required this.s, required this.run, required this.onClose});
  final MapSource src;
  final Json s;
  final Future<void> Function(String method, Map<String, dynamic> params) run;
  final VoidCallback onClose;

  @override
  Widget build(BuildContext context) {
    final id = s['id'], from = s['from'] as String?;
    final sizes = ((s['sizes'] as List?) ?? const []).cast<Json>();
    final pack = (s['sticker'] as Map?)?['pack'] as Map?;
    final store = _storeOf(src);
    return Material(
      color: Palette.modal.withAlpha(0xF7),
      borderRadius: BorderRadius.circular(12),
      child: Padding(
        padding: const EdgeInsets.all(14),
        child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
          Row(children: [
            MapStickerFace(src: src, s: s, size: 44),
            const SizedBox(width: 10),
            Expanded(
              child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                Text(s['title'] as String, style: TextStyle(color: Palette.header, fontWeight: FontWeight.bold)),
                Text(s['detail'] as String, style: TextStyle(color: Palette.muted, fontSize: 12)),
              ]),
            ),
          ]),
          if (s['hint'] != null)
            Padding(padding: const EdgeInsets.only(top: 8), child: Text(s['hint'] as String, style: TextStyle(color: Palette.muted, fontSize: 12))),
          const SizedBox(height: 8),
          Wrap(spacing: 8, children: [
            for (final z in sizes)
              ChoiceChip(
                label: Text(z['label'] as String),
                selected: z['chosen'] == true,
                onSelected: (_) => run('map_size_sticker', {'id': id, 'size': z['size']}),
              ),
          ]),
          Wrap(spacing: 8, children: [
            OutlinedButton(
              onPressed: () {
                onClose();
                run(from == null ? 'map_remove_sticker' : 'map_hide_sticker', {'id': id, if (from != null) 'from': from});
              },
              child: Text(s['remove'] as String),
            ),
            if (pack != null && store != null)
              TextButton(
                onPressed: () => showStickerPack(context, store, pack.cast<String, dynamic>(), marked: (s['sticker'] as Map)['sticker_id'] as int, here: false),
                child: Text(s['pack_label'] as String),
              ),
          ]),
        ]),
      ),
    );
  }
}

/// The map's people picker, ticking [to].
typedef TickPeople = Widget Function(Set<String> to, void Function() changed);

/// Asks which, then for whom, and puts it up: [at] is core's `At` ({'spot': [lat, lon]}
/// or {'friend': aci}), [pin] the friend's name for the latter.
Future<void> showPutSticker(BuildContext context,
    {required MapSource src, required Json at, String? pin, required bool nobody, required TickPeople who, required Future<void> Function(String, Map<String, dynamic>) run}) async {
  final art = nobody ? null : await src.pickArt(context);
  if (!context.mounted || (art == null && !nobody)) return;
  return showModalBottomSheet<void>(
    context: context,
    isScrollControlled: true,
    builder: (_) => PutStickerSheet(src: src, at: at, pin: pin, nobody: nobody, who: who, art: art, run: run),
  );
}

class PutStickerSheet extends StatefulWidget {
  const PutStickerSheet({super.key, required this.src, required this.at, this.pin, required this.nobody, required this.who, this.art, required this.run});
  final MapSource src;
  final Json at;
  final String? pin;
  /// No friend on our map to see one.
  final bool nobody;
  final TickPeople who;

  /// What was picked (null: there's nobody to see it).
  final Json? art;
  final Future<void> Function(String method, Map<String, dynamic> params) run;
  @override
  State<PutStickerSheet> createState() => _PutStickerSheetState();
}

class _PutStickerSheetState extends State<PutStickerSheet> {
  late final Map<String, dynamic> words = Pure.mapStickerEditor(widget.pin);
  late Json? art = widget.art;
  final to = <String>{};

  Future<void> _change() async {
    final other = await widget.src.pickArt(context);
    if (mounted && other != null) setState(() => art = other);
  }

  void _put() {
    final sticker = art!['sticker'];
    Navigator.pop(context);
    widget.run('map_place_sticker', {
      'at': widget.at,
      'art': sticker != null ? {'sticker': sticker} : {'emoji': art!['emoji']},
      'to': to.toList(),
    });
  }

  @override
  Widget build(BuildContext context) {
    // The picker has its own margins.
    Widget pad(Widget child) => Padding(padding: const EdgeInsets.symmetric(horizontal: 16), child: child);
    Widget note(String t) => pad(Text(t, style: TextStyle(color: Palette.muted, fontSize: 12)));
    return SafeArea(
      child: SingleChildScrollView(
        padding: EdgeInsets.only(top: 16, bottom: 16 + MediaQuery.viewInsetsOf(context).bottom),
        child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          pad(Text(words['title'] as String, style: TextStyle(color: Palette.header, fontSize: 16, fontWeight: FontWeight.bold))),
          const SizedBox(height: 8),
          if (widget.nobody)
            note(words['nobody'] as String)
          else ...[
            Center(
              child: Semantics(button: true, child: InkWell(
                key: const ValueKey('map-art'),
                borderRadius: BorderRadius.circular(16),
                onTap: _change,
                child: Padding(padding: const EdgeInsets.all(8), child: MapStickerFace(src: widget.src, s: art!, size: 88)),
              )),
            ),
            const SizedBox(height: 8),
            if (widget.pin == null) widget.who(to, () => setState(() {})),
            note(words['note'] as String),
            const SizedBox(height: 12),
            pad(FilledButton(onPressed: art == null || (widget.pin == null && to.isEmpty) ? null : _put, child: Text(words['action'] as String))),
          ],
        ]),
      ),
    );
  }
}
