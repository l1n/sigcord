// The friend map's pins: large photos with a name and a line, several at
// one spot as one, and friends off the screen at its edge. Where each is
// comes from the stage (map_stage.dart), so only places change as the map
// moves; what's in a pin is built again when core's view changes.

import 'dart:math' as math;

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'map_host.dart';
import 'map_play/on_map.dart';
import 'map_play/pins.dart' show PinGive;
import 'map_play/play.dart' show rowOf;
import 'map_slot_status.dart';
import 'map_stage.dart';
import 'pure.dart';
import 'theme.dart';

/// How wide a pin's words may be.
const _wide = 156.0;

class MapPins extends StatelessWidget {
  const MapPins({super.key, required this.host, required this.onOpen, this.under = const []});
  final MapHost host;

  /// Several, tapped.
  final void Function(List<String> keys) onOpen;

  /// Drawn beneath them, placed anew each frame (stickers).
  final List<Widget Function()> under;

  @override
  Widget build(BuildContext context) {
    final friends = {for (final f in host.friends) f.aci: f};
    final made = <String, Widget>{};
    Widget spot(MapSpot s) {
      if (s.keys.length == 1 && s.keys[0] == mapMe) return made.putIfAbsent(mapMe, () => PinGive(play: playOf(host), child: _Me(host: host)));
      return made.putIfAbsent('${s.id}|${s.side.name}|${s.line}|${s.heading?.round()}', () {
        final who = [for (final k in s.keys) if (friends[k] case final f?) f];
        if (who.isEmpty) return const SizedBox.shrink();
        return s.keys.length == 1
            ? _Pin(host: host, friend: who[0], heading: s.heading, side: s.side, line: s.line)
            : _Together(
                host: host,
                friends: who,
                me: s.keys.contains(mapMe),
                side: s.side,
                line: s.line,
                // With us alone, theirs is the only card there is.
                onTap: () => who.length == 1 ? host.select(who[0].aci) : onOpen(s.keys));
      });
    }

    return ListenableBuilder(
      listenable: host.stage,
      builder: (context, _) {
        final spots = host.stage.spots;
        return Stack(clipBehavior: Clip.none, children: [
          Positioned.fill(child: IgnorePointer(child: CustomPaint(painter: _Threads(spots)))),
          for (final u in under) u(),
          for (final s in spots)
            Positioned(
              key: ValueKey('map-spot-${s.id}'),
              left: s.at.dx,
              top: s.at.dy,
              // About its own middle, whatever's under the name.
              child: FractionalTranslation(translation: const Offset(-0.5, 0), child: spot(s)),
            ),
        ]);
      },
    );
  }
}

/// From an opened spot's faces to where each really is.
class _Threads extends CustomPainter {
  _Threads(this.spots);
  final List<MapSpot> spots;
  @override
  void paint(Canvas canvas, Size size) {
    final line = Paint()
      ..color = Palette.header.withAlpha(0x99)
      ..strokeWidth = 1.5;
    for (final s in spots) {
      if (s.from case final from?) {
        canvas.drawLine(from, s.at, line);
        canvas.drawCircle(from, 3.5, line);
      }
    }
  }

  @override
  bool shouldRepaint(_Threads old) => spots.any((s) => s.from != null) || old.spots.any((s) => s.from != null);
}

/// Moves a pin so its photo's middle is on the spot (the box's top middle),
/// whichever side its words are on. Round everything that's touched: a
/// thing moved within what takes its touches is drawn where they don't
/// reach.
class _OnSpot extends StatelessWidget {
  const _OnSpot({required this.side, required this.size, required this.child});
  final MapSide side;

  /// The photo's.
  final double size;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final (up, by) = switch (side) { MapSide.below => (0.0, -size / 2), MapSide.above => (-1.0, size / 2), _ => (-0.5, 0.0) };
    return FractionalTranslation(translation: Offset(0, up), child: Transform.translate(offset: Offset(0, by), child: child));
  }
}

/// A pin's [photo] and the words on the side of it core found room.
class _Hung extends StatelessWidget {
  const _Hung({required this.photo, required this.size, required this.wide, required this.side, required this.words});
  final Widget photo;
  final double size;

  /// The photo's width, when several stand in it.
  final double wide;
  final MapSide side;
  final List<Widget> words;

  @override
  Widget build(BuildContext context) {
    if (side == MapSide.on) {
      // Hemmed in: the name across the photo's foot, no wider than it is.
      return SizedBox(
        width: wide,
        height: size,
        child: Stack(clipBehavior: Clip.none, children: [
          Positioned.fill(child: OverflowBox(maxWidth: wide + 24, maxHeight: size + 24, child: photo)),
          Positioned(
            left: 0,
            right: 0,
            bottom: 0,
            child: IgnorePointer(
              child: Center(
                child: Container(
                  padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 1),
                  decoration: BoxDecoration(color: Palette.menu, borderRadius: BorderRadius.circular(9)),
                  child: words.first,
                ),
              ),
            ),
          ),
        ]),
      );
    }
    if (side == MapSide.below || side == MapSide.above) {
      final face = SizedBox(width: _wide, height: size, child: OverflowBox(maxWidth: _wide, maxHeight: size + 24, child: photo));
      return SizedBox(
        width: _wide,
        child: Column(mainAxisSize: MainAxisSize.min, children: side == MapSide.above ? [...words, const SizedBox(height: 4), face] : [face, const SizedBox(height: 3), ...words]),
      );
    }
    final right = side == MapSide.right;
    final said = SizedBox(width: _wide, child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: right ? CrossAxisAlignment.start : CrossAxisAlignment.end, children: words));
    // As wide on both sides, so the photo stays on the spot.
    const none = SizedBox(width: _wide);
    return Row(mainAxisSize: MainAxisSize.min, children: [
      right ? none : said,
      const SizedBox(width: 5),
      SizedBox(width: wide, height: size, child: OverflowBox(maxWidth: wide + 24, maxHeight: size + 24, child: photo)),
      const SizedBox(width: 5),
      right ? said : none,
    ]);
  }
}

/// The pin we're in, alone or with friends, whatever it says: the on-device
/// tests follow it as the phone moves (scripts/device-itest.sh, and iOS's
/// LocationUITests.swift).
const _mine = 'map-me';

/// Our own face, edged in our colour.
Widget _ourFace(MapHost host, double size) => DecoratedBox(
      decoration: BoxDecoration(color: Palette.accent, shape: BoxShape.circle, boxShadow: const [BoxShadow(color: Color(0x55000000), blurRadius: 6, offset: Offset(0, 1))]),
      child: Padding(padding: const EdgeInsets.all(3), child: faceOn(host)('', '', size)),
    );

class _Me extends StatelessWidget {
  const _Me({required this.host});
  final MapHost host;
  @override
  Widget build(BuildContext context) => FractionalTranslation(
        translation: const Offset(0, -0.5),
        child: Semantics(
          container: true,
          identifier: _mine,
          label: 'Your location',
          excludeSemantics: true,
          // Not for touching: a sticker under it still is.
          child: IgnorePointer(child: _ourFace(host, 42)),
        ),
      );
}

class _Pin extends StatelessWidget {
  const _Pin({required this.host, required this.friend, required this.heading, required this.side, required this.line});
  final MapHost host;
  final MapFriend friend;
  final double? heading;
  final MapSide side;
  final bool line;

  @override
  Widget build(BuildContext context) {
    final f = friend, on = f.aci == host.selected;
    final size = on ? 68.0 : 54.0, ring = ringColor(f.json);
    final battery = f.look['battery'] as Map?;
    return _OnSpot(side: side, size: size + 7, child: Semantics(
      container: true,
      button: true,
      label: [f.name, f.line].where((s) => s.isNotEmpty).join(', '),
      excludeSemantics: true,
      onTap: () => host.select(f.aci),
      child: RepaintBoundary(
        child: GestureDetector(
          key: ValueKey('map-pin-${f.aci}'),
          behavior: HitTestBehavior.deferToChild,
          // First their card; the ring round an open one, their story.
          onTap: () => on && (rowOf(f.json['story'])?['count'] as int? ?? 0) > 0 ? openStory(context, host, f.aci) : host.select(f.aci),
          child: _Hung(
            size: size + 7,
            wide: size + 7,
            side: side,
            photo: Center(
              child: PinGive(play: playOf(host), aci: f.aci, child: SizedBox.square(
                dimension: size + 7,
                child: Stack(clipBehavior: Clip.none, alignment: Alignment.center, children: [
                  if (heading case final h?)
                    Positioned.fill(
                      child: OverflowBox(
                        maxWidth: size + 40,
                        maxHeight: size + 40,
                        child: Transform.rotate(angle: h * math.pi / 180, child: CustomPaint(size: Size.square(size + 40), painter: _Arrow(ring, size / 2 + 5))),
                      ),
                    ),
                  DecoratedBox(
                    decoration: const BoxDecoration(shape: BoxShape.circle, boxShadow: [BoxShadow(color: Color(0x66000000), blurRadius: 8, offset: Offset(0, 2))]),
                    child: IgnorePointer(child: host.face(f.aci, f.name, size, ring: ring)),
                  ),
                  if (battery != null) side == MapSide.on ? Positioned(right: -8, top: -4, child: MapBattery(battery)) : Positioned(right: -8, bottom: -2, child: MapBattery(battery)),
                  // No room for the words: a mark for them.
                  if (!line) Positioned(left: -3, top: side == MapSide.on ? -3 : null, bottom: side == MapSide.on ? null : -3, child: MapDoing(f)),
                ]),
              )),
            ),
            words: [
              if (side == MapSide.on) Text(f.name, maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(color: Palette.header, fontSize: 11, fontWeight: FontWeight.w700)) else MapPinText(f.name, size: 13.5),
              if (line) MapStatus(friend: f, at: MapStatusAt.pin),
            ],
          ),
        ),
      ),
    ));
  }
}

/// Low or charging; core says when there's one at all.
class MapBattery extends StatelessWidget {
  const MapBattery(this.battery, {super.key});
  final Map battery;

  @override
  Widget build(BuildContext context) {
    final low = battery['low'] == true, charging = battery['charging'] == true;
    final ink = low ? Colors.white : Palette.header;
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 1),
      decoration: BoxDecoration(
          color: low ? Palette.dangerFill : Palette.menu, borderRadius: BorderRadius.circular(9), border: Border.all(color: Palette.chat, width: 1.5)),
      child: Row(mainAxisSize: MainAxisSize.min, children: [
        if (charging) Icon(Icons.bolt, size: 11, color: ink),
        Text(battery['text'] as String, style: TextStyle(color: ink, fontSize: 10.5, fontWeight: FontWeight.w700)),
      ]),
    );
  }
}

/// Which way they're going: a point on the ring.
class _Arrow extends CustomPainter {
  _Arrow(this.color, this.radius);
  final Color color;
  final double radius;
  @override
  void paint(Canvas canvas, Size size) {
    final c = size.center(Offset.zero);
    final p = Path()
      ..moveTo(c.dx, c.dy - radius - 11)
      ..lineTo(c.dx + 10, c.dy - radius + 2)
      ..lineTo(c.dx - 10, c.dy - radius + 2)
      ..close();
    canvas.drawPath(p, Paint()..color = color);
  }

  @override
  bool shouldRepaint(_Arrow old) => old.color != color || old.radius != radius;
}

/// Friends at one spot, and us if we're there: up to three faces, how many
/// more, and their names.
class _Together extends StatelessWidget {
  const _Together({required this.host, required this.friends, required this.me, required this.side, required this.line, required this.onTap});
  final MapHost host;
  final List<MapFriend> friends;
  final bool me;
  final MapSide side;
  final bool line;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    const size = 46.0;
    // Two stand side by side; more overlap.
    final n = friends.length + (me ? 1 : 0), step = n == 2 ? 42.0 : 28.0;
    final shown = [
      for (final f in friends.take(me ? 2 : 3))
        IgnorePointer(
          child: Stack(clipBehavior: Clip.none, children: [
            host.face(f.aci, f.name, size, ring: ringColor(f.json)),
            // With one friend their line is written out below.
            if (friends.length > 1) Positioned(left: -3, bottom: -3, child: MapDoing(f)),
            if (f.look['battery'] case final Map b?) Positioned(left: -8, top: -4, child: MapBattery(b)),
          ]),
        ),
      if (me) _ourFace(host, size - 1),
    ];
    final rest = n - shown.length;
    final wide = size + 7 + step * (shown.length - 1 + (rest > 0 ? 1 : 0));
    final names = Pure.mapTogether([if (me) Pure.mapWord('you'), for (final f in friends) f.name]);
    return _OnSpot(side: side, size: size + 7, child: Semantics(
      container: true,
      button: true,
      identifier: me ? _mine : null,
      // Who's here, then what each is doing.
      label: friends.length == 1
          ? [names, friends[0].line].where((s) => s.isNotEmpty).join(', ')
          : [names, for (final f in friends) if (f.line.isNotEmpty) '${f.name}, ${f.line}'].join('. '),
      excludeSemantics: true,
      onTap: onTap,
      child: RepaintBoundary(
        child: GestureDetector(
          key: ValueKey(friends.length == 1 ? 'map-pin-${friends[0].aci}' : 'map-together-${friends.map((f) => f.aci).join(' ')}'),
          onTap: onTap,
          child: _Hung(
            size: size + 7,
            wide: wide,
            side: side,
            photo: Center(
              child: Listener(
                // The faces let touches by; the row of them takes them.
                behavior: HitTestBehavior.opaque,
                child: SizedBox(
                width: wide,
                height: size + 7,
                child: Stack(clipBehavior: Clip.none, children: [
                  if (rest > 0)
                    Positioned(
                      left: step * shown.length,
                      child: CircleAvatar(
                        radius: size / 2 + 2.5,
                        backgroundColor: Palette.header,
                        child: CircleAvatar(
                            radius: size / 2,
                            backgroundColor: Palette.menu,
                            child: Padding(padding: const EdgeInsets.only(left: 12), child: Text('+$rest', style: TextStyle(color: Palette.header, fontSize: 14, fontWeight: FontWeight.w700)))),
                      ),
                    ),
                  for (var i = shown.length - 1; i >= 0; i--)
                    Positioned(left: step * i, child: shown[i]),
                ]),
              )),
            ),
            words: [
              if (side == MapSide.on) Text(names, maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(color: Palette.header, fontSize: 11, fontWeight: FontWeight.w700)) else MapPinText(names, size: 12.5),
              if (line && friends.length == 1) MapStatus(friend: friends[0], at: MapStatusAt.pin),
            ],
          ),
        ),
      ),
    ));
  }
}

/// Friends off the screen: a face, which way, and how far.
class MapEdges extends StatelessWidget {
  const MapEdges({super.key, required this.host, required this.onSeveral});
  final MapHost host;
  final void Function(List<String> keys) onSeveral;

  @override
  Widget build(BuildContext context) {
    final friends = {for (final f in host.friends) f.aci: f};
    return ListenableBuilder(
      listenable: host.stage,
      builder: (context, _) => Stack(children: [
        for (final e in host.stage.edges)
          if (friends[e.keys.first] case final f?)
            Positioned(
              key: ValueKey('map-edge-${f.aci}'),
              left: e.at.dx - 32,
              top: e.at.dy - 32,
              child: Semantics(
                button: true,
                label: '${Pure.mapTogether([for (final k in e.keys) friends[k]?.name ?? ''])}, ${e.away}',
                excludeSemantics: true,
                onTap: () => e.keys.length == 1 ? host.select(f.aci) : onSeveral(e.keys),
                child: GestureDetector(
                  behavior: HitTestBehavior.opaque,
                  onTap: () => e.keys.length == 1 ? host.select(f.aci) : onSeveral(e.keys),
                  child: SizedBox(
                    width: 64,
                    height: 64,
                    child: Stack(alignment: Alignment.center, clipBehavior: Clip.none, children: [
                      Transform.rotate(angle: e.turn * math.pi / 180, child: CustomPaint(size: const Size.square(64), painter: _Arrow(Palette.menu, 19))),
                      DecoratedBox(
                        decoration: const BoxDecoration(shape: BoxShape.circle, boxShadow: [BoxShadow(color: Color(0x55000000), blurRadius: 5)]),
                        child: IgnorePointer(child: host.face(f.aci, f.name, 34, ring: Palette.menu)),
                      ),
                      Positioned(
                        bottom: 3,
                        child: Container(
                          padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 1),
                          decoration: BoxDecoration(color: Palette.menu, borderRadius: BorderRadius.circular(8)),
                          child: Text(e.away, style: TextStyle(color: Palette.header, fontSize: 10, fontWeight: FontWeight.w600)),
                        ),
                      ),
                      if (e.keys.length > 1)
                        Positioned(
                          right: 6,
                          top: 6,
                          child: CircleAvatar(
                              radius: 8.5, backgroundColor: Palette.accent, child: Text('${e.keys.length}', style: TextStyle(color: Palette.onAccent, fontSize: 10, fontWeight: FontWeight.w700))),
                        ),
                    ]),
                  ),
                ),
              ),
            ),
      ]),
    );
  }
}
