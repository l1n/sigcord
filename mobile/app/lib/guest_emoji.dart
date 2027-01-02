// Emoji of other Discord servers that a bridge brought along with messages
// (guild-core's guest_emoji.rs), under the server's own in its settings: the
// only place that lists them, to take one out.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'pure.dart';
import 'store.dart';
import 'theme.dart';

class GuestEmoji extends StatefulWidget {
  const GuestEmoji({super.key, required this.store, required this.own, required this.row});
  final GuildStore store;

  /// The server's own, as the store has them: read again when these are.
  final List<Json> own;
  final Widget Function(Json) row;
  @override
  State<GuestEmoji> createState() => _GuestEmojiState();
}

class _GuestEmojiState extends State<GuestEmoji> {
  List<Json> _guests = const [];

  @override
  void initState() {
    super.initState();
    _load();
  }

  @override
  void didUpdateWidget(GuestEmoji old) {
    super.didUpdateWidget(old);
    if (!identical(old.own, widget.own)) _load();
  }

  Future<void> _load() async {
    List<Json> found;
    try {
      found = ((await widget.store.guild.call('guest_emoji', {'server': widget.store.serverId})) as List).cast<Json>();
    } catch (_) {
      return;
    }
    if (mounted) setState(() => _guests = found);
  }

  @override
  Widget build(BuildContext context) {
    if (_guests.isEmpty) return const SizedBox.shrink();
    final words = Pure.serverWords('emoji');
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      Padding(
        padding: const EdgeInsets.fromLTRB(16, 16, 16, 2),
        child: Text(words['guests_heading'] as String, style: TextStyle(fontSize: 12, fontWeight: FontWeight.w700, color: Palette.muted)),
      ),
      Padding(
        padding: const EdgeInsets.fromLTRB(16, 0, 16, 4),
        child: Text(words['guests_note'] as String, style: TextStyle(fontSize: 12.5, color: Palette.muted)),
      ),
      for (final e in _guests) widget.row(e),
    ]);
  }
}
