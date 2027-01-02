// What goes round a friend's photo on the map. A slot (map_host.dart): a
// story they've put up shows here; until then it's the plain ring.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'map_host.dart';
import 'map_play/on_map.dart';
import 'map_play/pins.dart';
import 'map_play/play.dart' show rowOf, rowsOf;
import 'pure.dart';
import 'theme.dart';

/// [child] is [size] across; the ring adds [width] and [gap] each side.
class MapStoryRing extends StatelessWidget {
  const MapStoryRing({super.key, required this.host, required this.aci, required this.size, required this.color, required this.child});
  final MapHost host;
  final String aci;
  final double size;
  final Color color;
  final Widget child;

  /// How much wider than the photo it is, on each side.
  static double around(double size) => size >= 50 ? 3.5 : 2.5;

  @override
  Widget build(BuildContext context) {
    final story = rowOf(rowsOf(host.view['friends']).where((f) => f['aci'] == aci).firstOrNull?['story']);
    if ((story?['count'] as int? ?? 0) == 0) {
      return DecoratedBox(
        decoration: BoxDecoration(color: color, shape: BoxShape.circle),
        child: Padding(padding: EdgeInsets.all(around(size)), child: child),
      );
    }
    const gap = 0.5;
    return Semantics(button: true, label: Pure.chat('map', 'story'), excludeSemantics: true, onTap: () => openStory(context, host, aci), child: GestureDetector(
      key: ValueKey('map-story-ring-$aci'),
      onTap: () => openStory(context, host, aci),
      child: DecoratedBox(
        decoration: BoxDecoration(color: Palette.chat, shape: BoxShape.circle),
        child: StoryRing(story: story, size: size, gap: gap, width: around(size) - gap, child: child),
      ),
    ));
  }
}
