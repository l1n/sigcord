// A sticker's picture in the panel's grid and strip (DESIGN.md, The
// expression panel): a faint round shape until it's drawn, never a gap,
// and its turn to load is the order on screen; one scrolled past before
// its turn is left out, so a jump doesn't wait for what it jumped over.
import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'messages.dart' show PackImage;
import 'store.dart';

/// Whose turn it is to load: [most] at once, the rest in the order asked.
class PictureTurns {
  static const most = 4;
  static final _of = Expando<PictureTurns>();
  static PictureTurns of(GuildStore store) => _of[store] ??= PictureTurns();

  final _waiting = <Future<Object?> Function()>[];

  /// Loaded once: drawn at once from what the store keeps.
  final had = <(String, int)>{};
  var _running = 0;

  void ask(Future<Object?> Function() load) {
    _waiting.add(load);
    _next();
  }

  void leave(Future<Object?> Function() load) => _waiting.remove(load);

  void _next() {
    while (_running < most && _waiting.isNotEmpty) {
      _running++;
      unawaited(_waiting.removeAt(0)().then<void>((_) {}, onError: (_) {}).whenComplete(() {
        _running--;
        _next();
      }));
    }
  }
}

class PanelImage extends StatefulWidget {
  PanelImage({required this.store, required this.packId, required this.packKey, required this.stickerId, required this.size, this.fallback, this.still = false})
      : super(key: ValueKey((packId, stickerId)));
  final GuildStore store;
  final String packId, packKey;
  final int stickerId;
  final double size;
  final String? fallback;

  /// Its first frame only (the strip's covers): the engine decodes every
  /// moving picture's frames one at a time, so each one playing makes the
  /// next picture wait.
  final bool still;
  @override
  State<PanelImage> createState() => _PanelImageState();
}

class _PanelImageState extends State<PanelImage> {
  late final turns = PictureTurns.of(widget.store);
  late bool _turn = turns.had.contains((widget.packId, widget.stickerId));

  @override
  void initState() {
    super.initState();
    if (!_turn) turns.ask(_load);
  }

  @override
  void dispose() {
    turns.leave(_load);
    super.dispose();
  }

  Future<Object?> _load() async {
    final w = widget;
    final b = await w.store.image(w.packId, w.packKey, w.stickerId);
    if (b != null) turns.had.add((w.packId, w.stickerId));
    if (mounted) setState(() => _turn = true);
    return b;
  }

  @override
  Widget build(BuildContext context) => _turn
      ? PackImage(
          store: widget.store,
          packId: widget.packId,
          packKey: widget.packKey,
          stickerId: widget.stickerId,
          size: widget.size,
          fallback: widget.fallback,
          placeholder: true,
          still: widget.still,
        )
      : PackImage.shape(widget.size);
}
