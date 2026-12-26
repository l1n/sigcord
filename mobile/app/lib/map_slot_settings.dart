// The map's menu: who sees us, our places, footprint and stickers. A slot
// (map_host.dart): a setting of the map's is a row in [MapSettings].

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'map_extras.dart' show openMapExtra;
import 'map_host.dart';
import 'map_looks.dart';
import 'map_play/meeting.dart' show showShakeHow;
import 'map_play/on_map.dart';
import 'map_play/play.dart' show rowOf, rowsOf;
import 'map_widgets.dart' show MapWidgets;
import 'pure.dart';
import 'theme.dart';

void showMapSettings(BuildContext context, MapHost host) => showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      showDragHandle: true,
      builder: (ctx) => SafeArea(child: MapSettings(host: host)),
    );

class MapSettings extends StatelessWidget {
  const MapSettings({super.key, required this.host});
  final MapHost host;

  @override
  Widget build(BuildContext context) {
    final nav = Navigator.of(context);
    Widget row(String word, IconData icon, VoidCallback go) => ListTile(
          key: ValueKey('map-settings-$word'),
          leading: Icon(icon, color: Palette.muted),
          title: Text(Pure.mapWord(word), style: TextStyle(color: Palette.text)),
          onTap: () {
            Navigator.pop(context);
            go();
          },
        );
    final play = playOf(host), shake = rowOf(host.view['shake']), refused = rowsOf(host.view['refused']);
    Widget own(String key, IconData icon, String word, VoidCallback go) => ListTile(
          key: ValueKey('map-settings-$key'),
          leading: Icon(icon, color: Palette.muted),
          title: Text(word, style: TextStyle(color: Palette.text)),
          onTap: () {
            Navigator.pop(context);
            go();
          },
        );
    return ListView(shrinkWrap: true, padding: const EdgeInsets.only(bottom: 8), children: [
      Padding(
        padding: const EdgeInsets.fromLTRB(16, 0, 16, 8),
        child: Text(Pure.mapWord('settings'), style: TextStyle(color: Palette.header, fontSize: 18, fontWeight: FontWeight.w800)),
      ),
      Padding(
        padding: const EdgeInsets.fromLTRB(16, 4, 16, 6),
        child: Text(Pure.mapWord('colours'), style: TextStyle(color: Palette.muted, fontSize: 13, fontWeight: FontWeight.w700)),
      ),
      MapColours(src: host.src),
      row('sharing', Icons.share_location, host.sharing),
      if (rowOf(host.view['gates'])?['title'] case final String title) own('gates', Icons.shield_outlined, title, () => openMapExtra(nav, host.src, 'map-gates')),
      row('places', Icons.place_outlined, host.places),
      row('footprint', Icons.directions_walk, host.footprint),
      row('explored', Icons.explore_outlined, () => openMapExtra(nav, host.src, 'map-explored')),
      row('closest', Icons.favorite_border, () => openMapExtra(nav, host.src, 'map-closest')),
      row('listening', Icons.music_note, () => openMapExtra(nav, host.src, 'map-listening')),
      if (!MapWidgets.none) row('widgets', Icons.widgets_outlined, () => openMapExtra(nav, host.src, 'map-widgets')),
      if ((host.view['stickers'] as List?)?.isNotEmpty ?? false) row('stickers', Icons.emoji_emotions_outlined, host.stickers),
      if (play.word('ask_someone') case final word?) own('ask', Icons.person_pin_circle_outlined, word, () => askSomeone(host, word)),
      if (shake?['title'] case final String title) own('shake', Icons.vibration, title, () => showShakeHow(host.context, shake!)),
      // Friends we said may not ask us again.
      if (play.word('refused') case final word? when refused.isNotEmpty) ...[
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
          child: Text(word, style: TextStyle(color: Palette.muted, fontSize: 13, fontWeight: FontWeight.w700)),
        ),
        for (final p in refused)
          ListTile(
            leading: host.face(p['aci'] as String, p['name'] as String? ?? '', 36),
            title: Text(p['name'] as String? ?? '', style: TextStyle(color: Palette.text)),
            trailing: play.word('allow') == null
                ? null
                : TextButton(
                    key: ValueKey('map-allow-${p['aci']}'),
                    onPressed: () {
                      Navigator.pop(context);
                      host.run('map_allow_asks', {'aci': p['aci']});
                    },
                    child: Text(play.word('allow')!)),
          ),
      ],
    ]);
  }
}
