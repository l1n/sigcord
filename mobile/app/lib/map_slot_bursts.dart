// Drawn over the whole map, under nothing: a buzz landing, a burst of
// emoji at a friend's pin, what they ask. A slot (map_host.dart). Only its
// own cards take touches; [MapHost.stage] says where each pin is this moment.

import 'package:flutter/widgets.dart';

import 'map_host.dart';
import 'map_play/on_map.dart';

class MapBursts extends StatelessWidget {
  const MapBursts({super.key, required this.host});
  final MapHost host;

  @override
  Widget build(BuildContext context) => PlayLayer(host: host);
}
