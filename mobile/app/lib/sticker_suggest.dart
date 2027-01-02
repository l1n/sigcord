// Stickers for what's in the message box, in a small row above it, as
// Signal's (see DESIGN.md, The expression panel): the box holds one emoji,
// or `:word`. Whether it asks, and for which, is core's
// (`suggest_stickers`), from the packs this device has read.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'emoji.dart' show maybeHasEmoji;
import 'messages.dart' show PackImage;
import 'sticker_panel.dart' show stickerSeg;
import 'store.dart';
import 'theme.dart';
import 'pure.dart';

class StickerSuggestions extends StatefulWidget {
  const StickerSuggestions({super.key, required this.store, required this.text, required this.onSend});
  final GuildStore store;
  final TextEditingController text;
  final void Function(Json sticker) onSend;

  @override
  State<StickerSuggestions> createState() => _StickerSuggestionsState();
}

class _StickerSuggestionsState extends State<StickerSuggestions> {
  List<Json> found = const [];
  String _asked = '';
  int _seq = 0;

  @override
  void initState() {
    super.initState();
    widget.text.addListener(_changed);
    _changed();
  }

  @override
  void dispose() {
    widget.text.removeListener(_changed);
    super.dispose();
  }

  Future<void> _changed() async {
    final t = widget.text.text.trim();
    if (t == _asked) return;
    _asked = t;
    final seq = ++_seq;
    // Most typing isn't worth a call: a sentence never asks.
    if (t.length > 40 || !(t.startsWith(':') || maybeHasEmoji(t))) {
      if (found.isNotEmpty) setState(() => found = const []);
      return;
    }
    List<Json> r;
    try {
      final s = widget.store;
      r = ((await s.guild.call('suggest_stickers', {'text': t, if (!s.isHome && s.serverId != null) 'server': s.serverId}) as List?) ?? const []).cast<Json>();
    } catch (_) {
      r = const [];
    }
    if (mounted && seq == _seq && (r.isNotEmpty || found.isNotEmpty)) setState(() => found = r);
  }

  @override
  Widget build(BuildContext context) {
    if (found.isEmpty) return const SizedBox.shrink();
    return Container(
      color: Palette.on(context).sidebar,
      height: 68,
      child: ListView.builder(
        key: const ValueKey('sticker-suggestions'),
        scrollDirection: Axis.horizontal,
        padding: const EdgeInsets.symmetric(horizontal: 8),
        itemExtent: 68,
        itemCount: found.length,
        itemBuilder: (context, i) {
          final s = stickerSeg(found[i]);
          return Semantics(
            button: true,
            label: Pure.chatLine('sticker', {'emoji': s['fallback'] ?? ''}),
            excludeSemantics: true,
            onTap: () => widget.onSend(s),
            child: InkWell(
              key: ValueKey('suggested ${s['pack_id']} ${s['sticker_id']}'),
              borderRadius: BorderRadius.circular(10),
              onTap: () => widget.onSend(s),
              child: Center(
                child: PackImage(
                    store: widget.store, packId: s['pack_id'] as String, packKey: s['pack_key'] as String, stickerId: s['sticker_id'] as int, size: 58, fallback: s['fallback'] as String?),
              ),
            ),
          );
        },
      ),
    );
  }
}
