// The buttons on a friend's card, in one row for a thumb. A slot
// (map_host.dart): more go in [mapActions].

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'call_ui.dart' show startDirectCall;
import 'map_host.dart';
import 'map_play/on_map.dart';
import 'map_play/play.dart' show rowOf;
import 'map_play/wheel.dart';
import 'pure.dart';
import 'theme.dart';

class MapAction {
  const MapAction(this.id, this.icon, this.label, this.onTap, {this.main = false});
  final String id;
  final IconData icon;
  final String label;
  final VoidCallback onTap;

  /// The one that's filled in.
  final bool main;
}

/// In order. Messaging is the box over them.
List<MapAction> mapActions(BuildContext context, MapHost host, MapFriend f) => [
      // On the wheel, where it can be held, when there is one.
      if (rowOf(f.json['play'])?['buzz'] != true) MapAction('buzz', Icons.vibration, Pure.mapWord('buzz'), () => host.buzz(f.aci), main: true),
      if (host.src.store case final store?) MapAction('call', Icons.call_outlined, Pure.mapWord('call'), () => startDirectCall(context, store, f.aci)),
      MapAction('trip', Icons.navigation_outlined, Pure.mapWord('on_my_way'), () => host.trip({'kind': 'friend', 'aci': f.aci}, f.name, {f.aci})),
      for (final (kind, may, icon) in const [('hang', 'ask_hang', Icons.waving_hand_outlined), ('location', 'ask_location', Icons.person_pin_circle_outlined)])
        if (rowOf(f.json['play'])?[may] == true)
          if (playOf(host).word(kind == 'hang' ? 'hang' : 'ask_location') case final word?) MapAction(may, icon, word, () => askFriend(host, f.aci, kind)),
      MapAction('sticker', Icons.emoji_emotions_outlined, Pure.mapWord('sticker'), () => host.sticker({'friend': f.aci}, f.name)),
    ];

/// Buzz and the favourites: one row at rest, the wheel once the card is up.
class MapThrow extends StatelessWidget {
  const MapThrow({super.key, required this.host, required this.friend});
  final MapHost host;
  final MapFriend friend;

  @override
  Widget build(BuildContext context) => ThrowWheel(play: playOf(host), friend: friend.json, layer: () => playOf(host).box, tall: 62);
}

class MapActions extends StatelessWidget {
  const MapActions({super.key, required this.host, required this.friend});
  final MapHost host;
  final MapFriend friend;

  @override
  Widget build(BuildContext context) => Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
        for (final a in mapActions(context, host, friend))
          Expanded(
            child: Semantics(button: true, child: InkWell(
              key: ValueKey('map-action-${a.id}'),
              borderRadius: BorderRadius.circular(14),
              onTap: () {
                unawaited(HapticFeedback.selectionClick());
                a.onTap();
              },
              child: Padding(
                padding: const EdgeInsets.symmetric(vertical: 4),
                child: Column(mainAxisSize: MainAxisSize.min, children: [
                  Container(
                    width: 48,
                    height: 48,
                    decoration: BoxDecoration(color: a.main ? Palette.accent : Palette.chip, shape: BoxShape.circle),
                    child: Icon(a.icon, size: 22, color: a.main ? Palette.onAccent : Palette.header),
                  ),
                  const SizedBox(height: 4),
                  // A quarter of the width each: whole, if smaller.
                  FittedBox(
                    fit: BoxFit.scaleDown,
                    child: Text(a.label, maxLines: 1, textScaler: MediaQuery.textScalerOf(context).clamp(maxScaleFactor: 1.3), style: TextStyle(color: Palette.text, fontSize: 12)),
                  ),
                ]),
              ),
            )),
          ),
      ]);
}
