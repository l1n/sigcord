// The map's playful half opened by name, for screenshots and clips on
// phones with no input injection (home.dart's SG_OPEN: "map-play-story"…).
// Each does what a finger would, on the demo.

import 'dart:async';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import '../map_host.dart';
import '../map_slot_more.dart' show mapFactIcons, showMapMore;
import '../map_slot_settings.dart' show showMapSettings;
import '../shake.dart' show ShakeToOpen;
import 'meeting.dart';
import 'moments.dart';
import 'on_map.dart';
import 'play.dart';
import 'wheel.dart' show showFavourites;

const mapPlayStates = 'map-play-';

/// What to open on the next map, once.
String? mapPlayShow;

Future<void> showMapPlay(MapHost host) async {
  final what = mapPlayShow;
  mapPlayShow = null;
  if (what == null) return;
  Future<void> wait(int ms) => Future<void>.delayed(Duration(milliseconds: ms));
  for (var i = 0; i < 40 && host.friends.isEmpty; i++) {
    await wait(100);
  }
  await wait(1200);
  final context = host.context;
  if (!context.mounted || host.friends.isEmpty) return;
  final play = playOf(host), f = host.friends.first;
  Offset thumb() => Offset(play.area.width * 0.5, play.area.height * 0.72);
  switch (what.substring(mapPlayStates.length)) {
    case 'card':
      host.select(f.aci);
    case 'burst':
      host.select(f.aci);
      await wait(1800);
      // Fast taps, then a held one.
      for (var i = 0; i < 9 && context.mounted; i++) {
        play.tap(f.aci, play.quick.first, thumb());
        await wait(130);
      }
      await wait(1500);
      if (!context.mounted) return;
      play.hold(f.aci, play.quick[1], thumb());
      await wait(3200);
      if (context.mounted) play.letGo();
    case 'buzz':
      host.select(f.aci);
      await wait(1800);
      if (!context.mounted) return;
      play.hold(f.aci, null, thumb());
      await wait(2500);
      if (context.mounted) play.letGo();
    case 'story':
      openStory(context, host, f.aci);
    case 'story-mine':
      openStory(context, host, null);
    case 'seen':
      openSeenAs(context, host, f.aci, f.name, factIcons: mapFactIcons);
    case 'chooser':
      host.shareWith(rowsOf(host.view['shares']).where((s) => s['aci'] == f.aci).firstOrNull ?? {'aci': f.aci, 'name': f.name});
    case 'favourites':
      unawaited(showFavourites(context, play));
    case 'more':
      showMapMore(context, host, f.aci);
    case 'settings':
      showMapSettings(context, host);
    case 'shake':
      unawaited(showShakeHow(context, rowOf(host.view['shake']) ?? const {}));
    case 'meet':
      play.meet?.call({'event': 'bump', 'shaken': true, 'from': f.aci, 'name': f.name});
  }
}

/// "map-play-away-ask" (or "-ask-hang", "-ask-location") and "-away-burst":
/// the demo's friend sends one six
/// seconds on, time to leave the app (or not) and see where it shows.
Future<void> sendMapPlay(MapSource src, String what) async {
  await Future<void>.delayed(const Duration(seconds: 6));
  final v = rowOf((await src.call('map_view') as Map)['view']) ?? const {};
  final ask = what.contains('-ask'), kind = ask ? RegExp(r'-ask-(.+)$').firstMatch(what)?.group(1) : null;
  final one = rowsOf(v[ask ? 'asks' : 'bursts']).where((x) => x['mine'] != true && (kind == null || x['kind'] == kind)).firstOrNull;
  if (one == null) return;
  final moments = MapMoments(src, overlay: () => ShakeToOpen.instance.overlay, vibrate: () {});
  await moments.take({
    'event': ask ? 'ask' : 'burst', 'from': one['aci'], 'kind': one['kind'], //
    'title': one['title'] ?? one['line'], 'body': one['body'] ?? one['counter'],
  });
}
