// The friend map's line about a friend: what they're doing, or how far and
// how fresh. A slot (map_host.dart): a status, a story or music goes here.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'map_host.dart';
import 'map_play/pins.dart';
import 'map_play/play.dart' show rowOf;
import 'theme.dart';

/// Where the line is.
enum MapStatusAt {
  /// Under their name on the map, over land and streets.
  pin,

  /// In the strip and the list of friends.
  row,

  /// On their card, with a second line for how far and how fresh.
  card,
}

/// A status where there's little room; core has the words.
String briefly(Map<String, dynamic> status) => (status['short'] ?? status['line']) as String? ?? '';

class MapStatus extends StatelessWidget {
  const MapStatus({super.key, required this.friend, required this.at});
  final MapFriend friend;
  final MapStatusAt at;

  @override
  Widget build(BuildContext context) {
    final look = friend.look, status = rowOf(friend.json['status']);
    Widget line(String text, TextStyle style) => Text(text, maxLines: 1, overflow: TextOverflow.ellipsis, style: style);
    switch (at) {
      case MapStatusAt.pin:
        if (status != null) return StatusPill({...status, 'line': briefly(status)}, width: 156);
        final text = look['pin'] as String?;
        return text == null ? const SizedBox.shrink() : MapPinText(text, size: 11.5, weight: FontWeight.w500);
      case MapStatusAt.row:
        if (status != null) return StatusLine(status, size: 12.5, color: Palette.muted);
        return line(friend.line, TextStyle(color: Palette.muted, fontSize: 12.5));
      case MapStatusAt.card:
        final doing = look['doing'] as String?, near = look['near'] as String? ?? '';
        // Large text takes the lines it needs to say it all.
        final lines = MediaQuery.textScalerOf(context).scale(15) > 19 ? 12 : 2;
        return Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
          if (status != null) StatusLine(status, size: 15, aside: true, lines: lines, lasting: !near.contains(status['lasting'] as String? ?? '-')) else if (doing != null) line(doing, TextStyle(color: Palette.text, fontSize: 15, fontWeight: FontWeight.w500)),
          if (near.isNotEmpty) line(near, TextStyle(color: Palette.muted, fontSize: 13)),
          LookingLine(line: friend.json['looking'] as String?),
        ]);
    }
  }
}

/// A mark on their face for what they're doing, where there's no room for
/// the words: the strip, and several at one spot.
class MapDoing extends StatelessWidget {
  const MapDoing(this.friend, {super.key});
  final MapFriend friend;

  @override
  Widget build(BuildContext context) {
    final doing = rowOf(friend.json['status'])?['icon'];
    if (doing == null) return const SizedBox.shrink();
    return Container(
      width: 21,
      height: 21,
      decoration: BoxDecoration(color: Palette.header, shape: BoxShape.circle, border: Border.all(color: Palette.modal, width: 2)),
      child: Icon(kindIcon(doing), size: 12, color: Palette.modal),
    );
  }
}

/// Words on the map itself, edged in the map's own shade so they read over
/// anything.
class MapPinText extends StatelessWidget {
  const MapPinText(this.text, {super.key, this.size = 13, this.weight = FontWeight.w700});
  final String text;
  final double size;
  final FontWeight weight;

  @override
  Widget build(BuildContext context) {
    final base = DefaultTextStyle.of(context).style.merge(TextStyle(fontSize: size, fontWeight: weight, height: 1.2));
    final edge = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = 3
      ..strokeJoin = StrokeJoin.round
      ..color = Palette.chat.withAlpha(0xE6);
    return Stack(alignment: Alignment.center, children: [
      // The same words beneath, as an outline.
      ExcludeSemantics(
        child: RichText(
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
          textScaler: MediaQuery.textScalerOf(context),
          text: TextSpan(text: text, style: TextStyle(fontFamily: base.fontFamily, fontSize: size, fontWeight: weight, height: 1.2, letterSpacing: base.letterSpacing, foreground: edge)),
        ),
      ),
      Text(text, maxLines: 1, overflow: TextOverflow.ellipsis, style: base.copyWith(color: Palette.header)),
    ]);
  }
}
