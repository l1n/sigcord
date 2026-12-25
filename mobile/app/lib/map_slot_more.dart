// A friend's page on the map: everything their location says, what we
// share with them and the servers in common. A slot (map_host.dart): what
// has no place on the card goes in [MapMore]'s list.

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'in_common.dart';
import 'attachments.dart' show NativeFiles;
import 'map_explored.dart' show FriendCompare;
import 'map_host.dart';
import 'map_play/on_map.dart';
import 'map_play/play.dart' show rowOf;
import 'pure.dart';
import 'store.dart';
import 'theme.dart';

/// Icons for core's names for a friend's facts (friend_map::words::Fact).
const mapFactIcons = {
  'place': Icons.place_outlined,
  'approximate': Icons.blur_circular,
  'frozen': Icons.ac_unit,
  'ghost': Icons.visibility_off_outlined,
  'distance': Icons.straighten,
  'updated': Icons.schedule,
  'charging': Icons.battery_charging_full,
  'battery': Icons.battery_std,
  'speed': Icons.speed,
  'weather': Icons.thermostat,
  'trip': Icons.navigation_outlined,
  'together': Icons.people_outline,
  'listening': Icons.music_note,
};

void showMapMore(BuildContext context, MapHost host, String aci) => showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      showDragHandle: true,
      builder: (ctx) => SafeArea(
        child: ConstrainedBox(
          constraints: BoxConstraints(maxHeight: MediaQuery.sizeOf(ctx).height * 0.8),
          child: MapMore(host: host, friend: host.friends.firstWhere((f) => f.aci == aci)),
        ),
      ),
    );

class MapMore extends StatelessWidget {
  const MapMore({super.key, required this.host, required this.friend});
  final MapHost host;
  final MapFriend friend;

  @override
  Widget build(BuildContext context) {
    final f = friend.json;
    final share = ((host.view['shares'] as List?) ?? const []).cast<Json>().where((s) => s['aci'] == friend.aci).firstOrNull;
    final play = playOf(host), muted = rowOf(f['play'])?['muted'] == true;
    Widget row(String key, IconData icon, String? word, VoidCallback go) => word == null
        ? const SizedBox.shrink()
        : ListTile(
            key: ValueKey('map-more-$key'),
            contentPadding: EdgeInsets.zero,
            leading: Icon(icon, color: Palette.muted),
            title: Text(word, style: TextStyle(color: Palette.text)),
            onTap: () {
              Navigator.pop(context);
              go();
            },
          );
    final under = host.context;
    return ListView(shrinkWrap: true, padding: const EdgeInsets.fromLTRB(16, 0, 16, 16), children: [
      Row(children: [
        host.face(friend.aci, friend.name, 48, ring: ringColor(f)),
        const SizedBox(width: 12),
        Expanded(child: Text(friend.name, style: TextStyle(color: Palette.header, fontSize: 18, fontWeight: FontWeight.w800))),
      ]),
      const SizedBox(height: 12),
      for (final x in ((f['facts'] as List?) ?? const []).cast<Json>())
        Padding(
          padding: const EdgeInsets.symmetric(vertical: 5),
          child: Row(children: [
            Icon(mapFactIcons[x['icon']] ?? Icons.info_outline, size: 20, color: Palette.muted),
            const SizedBox(width: 12),
            Expanded(
              child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                Text(x['text'] as String, style: TextStyle(color: Palette.text, fontSize: 14)),
                if (x['credit'] case final List credit) MapCredit(credit[0] as String, credit[1] as String, size: 11),
              ]),
            ),
          ]),
        ),
      InCommonView(
          key: ValueKey('in-common-${friend.aci}'),
          call: (m, p) => host.src.call(m, p),
          aci: friend.aci,
          store: host.src.store,
          onOpen: (group, server) {
            Navigator.pop(context);
            host.onOpen?.call(group, server);
          }),
      const SizedBox(height: 4),
      FriendCompare(source: host.src, aci: friend.aci),
      row('seen-as', Icons.visibility_outlined, play.word('seen_as'), () => openSeenAs(under, host, friend.aci, friend.name, factIcons: mapFactIcons)),
      row('mute', muted ? Icons.notifications_active_outlined : Icons.notifications_off_outlined, play.rules[muted ? 'unmute' : 'mute'] as String?,
          () => host.run('map_mute', {'aci': friend.aci, 'on': !muted})),
      ListTile(
        contentPadding: EdgeInsets.zero,
        leading: Icon(Icons.share_location, color: Palette.muted),
        title: Text(Pure.mapWord('sharing'), style: TextStyle(color: Palette.text)),
        subtitle: Text(Pure.mapShareLabel(share?['mode'] as String? ?? 'off', share?['until'] as int?), style: TextStyle(color: Palette.muted, fontSize: 12)),
        onTap: () {
          Navigator.pop(context);
          host.view['source'] == true ? host.shareWith(share ?? {'aci': friend.aci, 'name': friend.name}) : host.sharing();
        },
      ),
    ]);
  }
}

/// Whose map (or weather) it is, linked, as their licences ask.
class MapCredit extends StatelessWidget {
  const MapCredit(this.text, this.url, {super.key, this.size = 10});
  final String text;
  final String url;
  final double size;

  @override
  Widget build(BuildContext context) => Semantics(
        link: true,
        child: GestureDetector(
          onTap: () => NativeFiles.openUrl(url),
          child: Text(text, style: TextStyle(color: Palette.muted, fontSize: size)),
        ),
      );
}
