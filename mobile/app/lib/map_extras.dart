// What's around the friend map, from its menu (map_slot_settings.dart):
// where we've explored, our closest friends, what friends listen to, and
// the home screen's widgets. The words and rules are core's (friend_map/extras.rs).

import 'dart:async';
import 'dart:typed_data';

// ignore: deprecated_member_use (the SDK's Material, kept on purpose: see DESIGN.md)
import 'package:flutter/material.dart';

import 'fit_title.dart';
import 'map_explored.dart';
import 'map_gates.dart';
import 'map_host.dart';
import 'map_listening.dart';
import 'map_widgets.dart';
import 'pictures.dart';
import 'store.dart';
import 'theme.dart';

/// One of them, by its screenshot state's name.
Future<void> openMapExtra(NavigatorState nav, MapSource src, String open) => nav.push(MaterialPageRoute<void>(
    builder: (_) => switch (open) {
          'map-closest' => ClosestScreen(source: src),
          'map-listening' || 'map-listening-ask' => ListeningScreen(source: src, open: open),
          'map-widgets' => WidgetsScreen(source: src),
          'map-gates' => GatesScreen(source: src),
          _ => ExploredScreen(source: src, open: open),
        }));

/// Runs with the open account, beside FriendMapHub.
class MapExtrasHub {
  static void start(GuildStore store) {
    // Months are the phone's own.
    store.guild.call('map_offset', {'seconds': DateTime.now().timeZoneOffset.inSeconds}).catchError((_) => null);
    final src = StoreMapSource(store);
    NowPlaying.start(src);
    MapWidgets.start(store, src);
  }

  /// The account closed for good, or is to be linked again.
  static Future<void> stop() async {
    NowPlaying.stop();
    await MapWidgets.stop();
  }
}

class MapHeading extends StatelessWidget {
  const MapHeading(this.text, {super.key});
  final String text;
  @override
  Widget build(BuildContext context) => Padding(
        padding: const EdgeInsets.fromLTRB(16, 16, 16, 6),
        child: Text(text, style: TextStyle(color: Palette.header, fontSize: 16, fontWeight: FontWeight.w600)),
      );
}

/// A friend's photo, or their first letter; us without [aci].
class MapFace extends StatefulWidget {
  const MapFace({super.key, required this.source, required this.aci, required this.name, this.size = 36});
  final MapSource source;
  final String? aci;
  final String name;
  final double size;

  @override
  State<MapFace> createState() => _MapFaceState();
}

class _MapFaceState extends State<MapFace> {
  Uint8List? photo;
  Timer? _again;

  @override
  void initState() {
    super.initState();
    _ask();
  }

  /// A photo that wasn't to be had yet is asked for again, as the map does
  /// (the source remembers "none" for 20 s).
  void _ask() {
    final aci = widget.aci;
    if (aci == null) return;
    widget.source.avatar(aci).catchError((_) => null).then((b) {
      if (!mounted) return;
      if (b != null) return setState(() => photo = b);
      _again = Timer(const Duration(seconds: 21), _ask);
    });
  }

  @override
  void dispose() {
    _again?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => CircleAvatar(
        radius: widget.size / 2,
        backgroundColor: widget.aci == null ? Palette.accent : avatarColor(widget.aci!),
        backgroundImage: photo == null ? null : filling(MemoryImage(photo!), widget.size, context),
        child: photo != null
            ? null
            : Text(initialOf(widget.name),
                style: TextStyle(color: widget.aci == null ? Palette.onAccent : Colors.white, fontSize: widget.size * 0.42, fontWeight: FontWeight.bold)),
      );
}

class ClosestScreen extends StatefulWidget {
  const ClosestScreen({super.key, required this.source});
  final MapSource source;
  @override
  State<ClosestScreen> createState() => _ClosestScreenState();
}

class _ClosestScreenState extends State<ClosestScreen> {
  Json? view;

  @override
  void initState() {
    super.initState();
    _reload();
  }

  Future<void> _reload() async {
    final v = await widget.source.call('map_closest').catchError((_) => null) as Json?;
    if (v != null && mounted) setState(() => view = v);
  }

  @override
  Widget build(BuildContext context) {
    final v = view;
    if (v == null) return Scaffold(appBar: AppBar(), body: const Center(child: CircularProgressIndicator()));
    final friends = (v['friends'] as List).cast<Json>();
    return Scaffold(
      appBar: AppBar(title: FitTitle(v['title'] as String)),
      body: ListView(children: [
        Padding(padding: const EdgeInsets.all(16), child: Text(v['intro'] as String, style: TextStyle(color: Palette.muted))),
        SwitchListTile(
          title: Text(v['switch'] as String, style: TextStyle(color: Palette.text)),
          value: v['on'] == true,
          onChanged: (on) async {
            await widget.source.call('map_set_closest', {'on': on}).catchError((_) => null);
            await _reload();
          },
        ),
        if (v['on'] == true && friends.isEmpty)
          Padding(padding: const EdgeInsets.all(16), child: Text(v['empty'] as String, style: TextStyle(color: Palette.faint))),
        for (final f in friends)
          ListTile(
            leading: MapFace(source: widget.source, aci: f['aci'] as String, name: f['name'] as String),
            title: Text(f['name'] as String, style: TextStyle(color: Palette.text)),
          ),
      ]),
    );
  }
}

